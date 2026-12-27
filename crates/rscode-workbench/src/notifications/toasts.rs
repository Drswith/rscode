//! Floating bottom-right notification Toast stack (`DRS-327`, `ADR-0005` Decision E).
//!
//! Ported from:
//! - `$VSCODE_SRC/src/vs/workbench/browser/parts/notifications/media/notificationsToasts.css`
//!   (`8px` Modern / `4px` Classic toast radius, `452px` width)
//! - `$VSCODE_SRC/src/vs/workbench/browser/parts/notifications/media/notificationsList.css`
//!   (`6px 2px` Modern / `10px 5px` Classic card padding, `4px` Modern / `10px` Classic button gap)
//! - `$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/frostedGlass.css:14` (`92%`
//!   alpha `notifications.background` in Modern UI)
//!
//! Positioned `8px` above Status Bar, `8px` inset from right edge, `420px` wide,
//! stacking at most 3 cards with zero timers or heap allocations when idle.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::{Color, CursorIcon, Place, Style, Ui};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};

use super::store::{
    MAX_VISIBLE_TOASTS, NotificationId, NotificationItem, NotificationProgress,
    NotificationSeverity, NotificationsStore,
};
use crate::vsc_ui::{
    CORNER_RADIUS_LARGE, CORNER_RADIUS_SMALL, NOTIFICATION_TOAST_WIDTH, STATUS_BAR_HEIGHT,
    STATUS_BAR_MODERN_HEIGHT, STROKE_THICKNESS, VscPalette,
};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Toast edge inset from the right window border and top of the Status Bar (`8px`).
pub const TOAST_INSET_PX: f32 = 8.0;
/// Gap between stacked toast cards (`6px`).
pub const TOAST_STACK_GAP_PX: f32 = 6.0;
/// Throttle interval for indeterminate progress bar ticks while focused (`100ms`).
pub const INDETERMINATE_TICK_INTERVAL: Duration = Duration::from_millis(100);

/// Actions emitted by rendering the Toast stack or Center popover.
#[derive(Clone, Debug, Default)]
pub struct NotificationUiActions {
    /// Action button clicked `(id, action_index)`.
    pub action_clicked: Option<(NotificationId, usize)>,
    /// File link clicked `(path, line_1, col_1)`.
    pub link_clicked: Option<(PathBuf, u32, u32)>,
    /// Toast collapse `∨` clicked.
    pub collapse_id: Option<NotificationId>,
    /// Notification dismiss `×` clicked.
    pub dismiss_id: Option<NotificationId>,
    /// Toggle Do Not Disturb mode.
    pub toggle_dnd: bool,
    /// Clear all notifications (Center header).
    pub clear_all: bool,
    /// Collapse/close Center popover.
    pub close_center: bool,
}

/// Drives event-gated ~100ms repaints ONLY when an indeterminate progress bar is visible
/// AND the window is focused. Zero wakeups or allocations otherwise.
pub fn drive_indeterminate_progress(store: &mut NotificationsStore, ui: &mut Ui<'_>) {
    if !store.has_visible_indeterminate_progress() || !ui.window_focused() {
        store.last_indeterminate_tick = None;
        return;
    }
    let now = Instant::now();
    match store.last_indeterminate_tick {
        None => {
            store.last_indeterminate_tick = Some(now);
            ui.request_repaint_after(INDETERMINATE_TICK_INTERVAL);
        }
        Some(prev) => {
            let elapsed = now.saturating_duration_since(prev);
            if elapsed >= INDETERMINATE_TICK_INTERVAL {
                store.indeterminate_tick = store.indeterminate_tick.wrapping_add(1);
                store.last_indeterminate_tick = Some(now);
                ui.request_repaint_after(INDETERMINATE_TICK_INTERVAL);
            } else {
                ui.request_repaint_after(INDETERMINATE_TICK_INTERVAL - elapsed);
            }
        }
    }
}

// Only the line count is needed for layout. cpui wraps the original message when painting.
fn wrapped_lines(message: &str, limit: usize) -> usize {
    let mut lines = 0;
    for paragraph in message.split('\n') {
        lines += 1;
        let mut used = 0;
        for word in paragraph.split_whitespace() {
            let len = word.chars().count();
            if used > 0 && used + 1 + len <= limit {
                used += 1 + len;
            } else {
                lines += usize::from(used > 0) + (len - 1) / limit;
                used = (len - 1) % limit + 1;
            }
        }
    }
    lines
}

/// Estimates card height deterministically from content so the bottom-right stack anchors cleanly
/// without ever overflowing over the Status Bar.
#[must_use]
pub fn estimate_card_height(item: &NotificationItem, card_w: f32) -> f32 {
    let modern_ui = VscPalette::current().modern_ui;
    // notificationsViewer.ts uses 34px compact and 42px classic rows for message and details.
    let row_height = if modern_ui { 34.0 } else { 42.0 };
    // computePreferredHeight: 10px padding, 30px severity and 30px per action with 4px overlap.
    let actions = if item.toast_visible { 2.0 } else { 1.0 }; // Close and collapse.
    let text_w = card_w - 2.0 * STROKE_THICKNESS - 10.0 - 30.0 - actions * 30.0
        + (actions - 1.0) * 4.0;
    let chars_per_line = (text_w / 7.2).max(16.0) as usize;
    let lines = wrapped_lines(&item.message, chars_per_line);
    let detail_h = if item.progress_message.is_some() { 18.0 } else { 0.0 };
    let links_h = if item.links.is_empty() { 0.0 } else { 18.0 };
    let progress_h = if item.progress != NotificationProgress::None { 8.0 } else { 0.0 };
    // The first line is already included in the message row.
    let body_h = (lines.min(10) - 1) as f32 * 22.0;
    (2.0 * (row_height + STROKE_THICKNESS) + body_h + detail_h + links_h + progress_h).max(70.0)
}

/// Renders up to 3 stacked floating Toast cards above the bottom-right corner of the Status Bar.
#[allow(clippy::too_many_arguments)]
pub fn render_toast_stack(
    ui: &mut Ui<'_>,
    store: &mut NotificationsStore,
    win_w: f32,
    win_h: f32,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    actions: &mut NotificationUiActions,
) {
    let mut visible = store
        .items
        .iter()
        .rev()
        .filter(|item| item.toast_visible)
        .take(MAX_VISIBLE_TOASTS)
        .peekable();
    if visible.peek().is_none() {
        return;
    }

    let card_w = NOTIFICATION_TOAST_WIDTH.min((win_w - 16.0).max(280.0));
    let x = (win_w - card_w - TOAST_INSET_PX).max(TOAST_INSET_PX);
    let status_h = if VscPalette::current().modern_ui {
        STATUS_BAR_MODERN_HEIGHT
    } else {
        STATUS_BAR_HEIGHT
    };
    let mut bottom_y = (win_h - status_h - TOAST_INSET_PX).max(TOAST_INSET_PX);
    let modern_ui = VscPalette::current().modern_ui;
    let toast_radius = if modern_ui {
        CORNER_RADIUS_LARGE
    } else {
        CORNER_RADIUS_SMALL
    };
    let bg = notification_bg(theme);
    let border = notification_border(theme);
    // Exact `--vscode-shadow-lg: 0 0 12px rgba(0, 0, 0, 0.14)` (`notificationsToasts.css:50`, `style.css:70`).
    let shadow = VscPalette::current().widget_shadow.alpha(0.14);
    let tick = store.indeterminate_tick;

    // Render newest at bottom, older stacked upward (max 3).
    let pointer = ui.pointer();
    for item in visible {
        let est_h = estimate_card_height(item, card_w);
        let y = (bottom_y - est_h).max(8.0);
        let id = item.id;
        let est_rect = cpui::Rect::new(x, y, card_w, est_h);
        let card_hovered = pointer.is_some_and(|(px, py)| est_rect.contains(px, py));
        // Pure-CPU has no `backdrop-filter: blur(12px)`, so use opaque `bg` to prevent sharp bleed-through.
        let card_bg = if card_hovered {
            to_cpui_color(theme.colors.list_hover_bg.composite_over(theme.colors.quick_input_bg.opaque()))
        } else {
            bg
        };

        let (_, card_resp) = ui
            .overlay(Place::At(x, y))
            .w(card_w)
            .h(est_h)
            .bg(card_bg)
            .border(STROKE_THICKNESS, border)
            .rounded(toast_radius)
            .shadow(12, 0, shadow)
            .children_with_response(|ui| {
                // `notificationsToasts.css` / `notificationsList.css`: only reveal gear & collapse
                // icons while hovering the toast's main header band (keep layout slots & hit rects
                // for `m16_notifications.rs` deterministic clicks).
                let header_hovered = pointer.is_some_and(|(px, py)| {
                    px >= x && px <= x + card_w && py >= y && py <= y + (est_h - 56.0).max(28.0)
                });
                render_notification_card_body_inner(
                    ui,
                    item,
                    card_w,
                    tick,
                    true,
                    header_hovered,
                    theme,
                    icons,
                    font_kinds,
                    &mut store.rects,
                    actions,
                );
            });
        store.rects.toast_rects.push((id, card_resp.rect()));
        bottom_y = y - TOAST_STACK_GAP_PX;
    }
}

/// Shared card body rendered in both floating Toasts and `NOTIFICATIONS` Center rows.
#[allow(clippy::too_many_arguments)]
pub fn render_notification_card_body(
    ui: &mut Ui<'_>,
    item: &NotificationItem,
    card_w: f32,
    indeterminate_tick: u32,
    is_toast: bool,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    rects: &mut super::store::NotificationLayoutRects,
    actions: &mut NotificationUiActions,
) {
    render_notification_card_body_inner(
        ui,
        item,
        card_w,
        indeterminate_tick,
        is_toast,
        true,
        theme,
        icons,
        font_kinds,
        rects,
        actions,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_notification_card_body_inner(
    ui: &mut Ui<'_>,
    item: &NotificationItem,
    card_w: f32,
    indeterminate_tick: u32,
    is_toast: bool,
    show_secondary_toolbar: bool,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    rects: &mut super::store::NotificationLayoutRects,
    actions: &mut NotificationUiActions,
) {
    let fg = to_cpui_color(theme.colors.quick_input_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let accent = to_cpui_color(theme.colors.button.background);
    let pri_btn_fg = to_cpui_color(theme.colors.button.foreground);
    let link_fg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x3794FF)
    } else {
        Rgba8::rgb(0x006AB1)
    });
    let sev_fg = severity_color(item.severity, theme.is_dark);
    let id = item.id;

    let border = notification_border(theme);
    let pal = VscPalette::current();
    let (pad_x, pad_y, btn_gap) = if pal.modern_ui {
        (5.0, 7.0, 4.0)
    } else {
        (6.0, 10.0, 10.0)
    };
    let icon_sz = 16.0;
    let body_style = {
        let base = Style::column().w_fill().px(pad_x).py(pad_y).gap(6.0);
        if is_toast {
            base.h_fill().justify_between()
        } else {
            base
        }
    };
    ui.container(body_style)
        .children(|ui| {
            // Top row: severity icon + wrapping message + micro icon buttons.
            ui.container(Style::row().w_fill().gap(4.0).items_start())
                .children(|ui| {
                    ui.container(Style::row().pt(4.0).pl(4.0).pr(4.0).w(24.0))
                        .children(|ui| {
                            render_codicon(
                                ui,
                                icons,
                                font_kinds,
                                item.severity.icon_name(),
                                item.severity.fallback_glyph(),
                                icon_sz,
                                sev_fg,
                            );
                        });

                    ui.container(Style::column().fill().gap(2.0))
                        .children(|ui| {
                            ui.text(item.message.as_str())
                                .text_size(13)
                                .line_height(22)
                                .text_color(fg);
                            if let Some(detail) = &item.progress_message {
                                ui.text(detail.as_str())
                                    .text_size(12)
                                    .text_color(muted);
                            }
                            if !item.links.is_empty() {
                                ui.container(Style::row().w_fill().gap(8.0).items_center())
                                    .children(|ui| {
                                        for link in &item.links {
                                            let (_, lr) = ui
                                                .container(Style::row().items_center())
                                                .children_with_response(|ui| {
                                                    ui.text(link.label.as_str())
                                                        .text_size(12)
                                                        .text_color(link_fg);
                                                });
                                            if lr.hovered() {
                                                ui.set_cursor(CursorIcon::Pointer);
                                            }
                                            if lr.clicked() {
                                                actions.link_clicked = Some((
                                                    link.path.clone(),
                                                    link.line_1,
                                                    link.col_1,
                                                ));
                                            }
                                        }
                                    });
                            }
                        });

                    ui.container(Style::row().pr(14.0).gap(0.0).items_center())
                        .children(|ui| {
                            if is_toast {
                                let (_, dnd_r) = micro_icon_btn(ui, hover_bg, |ui| {
                                    if show_secondary_toolbar {
                                        render_codicon(
                                            ui,
                                            icons,
                                            font_kinds,
                                            "settings-gear",
                                            "⚙",
                                            13.0,
                                            muted,
                                        );
                                    }
                                });
                                if dnd_r.clicked() {
                                    actions.toggle_dnd = true;
                                }

                                let (_, col_r) = micro_icon_btn(ui, hover_bg, |ui| {
                                    if show_secondary_toolbar {
                                        render_codicon(
                                            ui,
                                            icons,
                                            font_kinds,
                                            "chevron-down",
                                            "∨",
                                            13.0,
                                            muted,
                                        );
                                    }
                                });
                                rects.collapse_rects.push((id, col_r.rect()));
                                if col_r.clicked() {
                                    actions.collapse_id = Some(id);
                                }
                            }

                            let (_, dis_r) = micro_icon_btn(ui, hover_bg, |ui| {
                                render_codicon(ui, icons, font_kinds, "close", "×", 13.0, muted);
                            });
                            rects.dismiss_rects.push((id, dis_r.rect()));
                            if dis_r.clicked() {
                                actions.dismiss_id = Some(id);
                            }
                        });
                });

            // Optional pure-CPU determinate or indeterminate progress bar.
            if item.progress != NotificationProgress::None {
                let track_w = (card_w - 20.0).max(80.0);
                let track_bg = to_cpui_color(if theme.is_dark {
                    Rgba8::rgb(0x3C3C3C)
                } else {
                    Rgba8::rgb(0xE0E0E0)
                });
                ui.container(
                    Style::row()
                        .w(track_w)
                        .h(2.0)
                        .bg(track_bg)
                        .overflow_hidden(),
                )
                .children(|ui| match item.progress {
                    NotificationProgress::Determinate(pct) => {
                        let fill_w = track_w * (pct.min(100) as f32 / 100.0);
                        ui.container(Style::row().w(fill_w).h(2.0).bg(accent))
                            .children(|_| {});
                    }
                    NotificationProgress::Indeterminate => {
                        let seg_w = (track_w * 0.28).max(40.0);
                        let travel = track_w + seg_w;
                        let phase = ((indeterminate_tick % 16) as f32) / 16.0;
                        let offset = (phase * travel - seg_w).clamp(0.0, track_w);
                        let vis_w = (seg_w - (seg_w - phase * travel).max(0.0))
                            .min(track_w - offset)
                            .max(4.0);
                        if offset > 0.0 {
                            ui.container(Style::row().w(offset).h(2.0))
                                .children(|_| {});
                        }
                        ui.container(Style::row().w(vis_w).h(2.0).bg(accent))
                            .children(|_| {});
                    }
                    NotificationProgress::None => {}
                });
            }

            // Footer row: `Source: <label>` left (Center only), Primary/Secondary buttons right (`26px`, `1px` border).
            ui.container(
                Style::row()
                    .w_fill()
                    .gap(8.0)
                    .items_center()
                    .justify_between(),
            )
            .children(|ui| {
                if is_toast {
                    ui.container(Style::row());
                } else {
                    ui.text(item.source_footer.as_str())
                        .text_size(11)
                        .truncate()
                        .text_color(muted);
                }

                if !item.actions.is_empty() {
                    // `notificationsList.css:106`: `.monaco-button { margin: 4px 5px; }`.
                    let btn_pb = if pal.modern_ui { 0.0 } else { 4.0 };
                    ui.container(Style::row().pr(0.0).pb(btn_pb).gap(btn_gap).items_center())
                        .children(|ui| {
                            let sec_fg = pal.btn_secondary_fg;
                            let sec_border = if pal.is_dark {
                                pal.input_border
                            } else if pal.modern_ui {
                                pal.btn_secondary_bg
                            } else {
                                border
                            };
                            let pri_hover = pal.btn_hover_bg;
                            for (a_idx, act) in item.actions.iter().enumerate() {
                                let (btn_bg, btn_fg, btn_border) = if act.is_primary {
                                    (accent, pri_btn_fg, pal.btn_border)
                                } else {
                                    (crate::transparent(), sec_fg, sec_border)
                                };
                                let (_, br) = ui
                                    .container(
                                        Style::row()
                                            .h(26.0)
                                            .px(8.0)
                                            .rounded(CORNER_RADIUS_SMALL)
                                            .border(STROKE_THICKNESS, btn_border)
                                            .bg(btn_bg)
                                            .center(),
                                    )
                                    .hover(|s| {
                                        s.bg(if act.is_primary {
                                            pri_hover
                                        } else {
                                            hover_bg
                                        })
                                    })
                                    .children_with_response(|ui| {
                                        ui.text(act.label.as_str())
                                            .text_size(12)
                                            .font_medium()
                                            .text_color(btn_fg);
                                    });
                                rects.action_rects.push((id, a_idx, br.rect()));
                                if br.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if br.clicked() {
                                    actions.action_clicked = Some((id, a_idx));
                                }
                            }
                        });
                }
            });
        });
}

fn micro_icon_btn(
    ui: &mut Ui<'_>,
    hover_bg: Color,
    content: impl FnOnce(&mut Ui<'_>),
) -> ((), cpui::Response) {
    let (_, resp) = ui
        .container(
            Style::row()
                .size(18.0, 20.0)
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

/// `--vscode-notifications-background` fallback derived from the active theme.
#[must_use]
pub fn notification_bg(theme: &ThemePackage) -> Color {
    to_cpui_color(theme.colors.quick_input_bg)
}

/// `--vscode-notifications-border` fallback derived from the active theme.
#[must_use]
pub fn notification_border(theme: &ThemePackage) -> Color {
    to_cpui_color(theme.colors.side_bar_border)
}

/// Severity icon color matching VS Code `1.151.1` `2026-dark.json` / `2026-light.json` / Classic.
#[must_use]
pub fn severity_color(severity: NotificationSeverity, is_dark: bool) -> Color {
    let modern_ui = VscPalette::current().modern_ui;
    match severity {
        NotificationSeverity::Info => to_cpui_color(if modern_ui {
            if is_dark {
                Rgba8::rgb(0x3A94BC) // `2026-dark.json:232` `notificationsInfoIcon.foreground`
            } else {
                Rgba8::rgb(0x0069CC) // `2026-light.json:237` `notificationsInfoIcon.foreground`
            }
        } else if is_dark {
            Rgba8::rgb(0x3794FF)
        } else {
            Rgba8::rgb(0x1A85FF)
        }),
        NotificationSeverity::Warning => to_cpui_color(if is_dark {
            Rgba8::rgb(0xCCA700)
        } else {
            Rgba8::rgb(0xBF8803)
        }),
        NotificationSeverity::Error => to_cpui_color(if is_dark {
            Rgba8::rgb(0xF14C4C)
        } else {
            Rgba8::rgb(0xE51400)
        }),
    }
}


#[cfg(test)]
mod tests {
    #[test]
    fn count_wraps_words_unicode_and_explicit_empty_lines() {
        assert_eq!(super::wrapped_lines("abc def", 7), 1);
        assert_eq!(super::wrapped_lines("abc def", 6), 2);
        assert_eq!(super::wrapped_lines("一二三四\n\n五", 2), 4);
    }
}
