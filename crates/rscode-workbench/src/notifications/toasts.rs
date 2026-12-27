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

/// Wraps a notification message cleanly on word boundaries with zero clipping in pure-CPU layout.
fn wrap_toast_message(message: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(16);
    let mut lines = Vec::new();
    for raw_line in message.split('\n') {
        let mut cur = String::new();
        for word in raw_line.split_whitespace() {
            if cur.is_empty() {
                if word.chars().count() <= limit {
                    cur.push_str(word);
                } else {
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        chunk.push(ch);
                        if chunk.chars().count() >= limit {
                            lines.push(std::mem::take(&mut chunk));
                        }
                    }
                    cur = chunk;
                }
            } else if cur.chars().count() + 1 + word.chars().count() <= limit {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(std::mem::take(&mut cur));
                cur.push_str(word);
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Computes the text column width for a toast/center card matching `notificationsList.css`.
/// Computes the text column width for a toast/center card matching `notificationsList.css`.
#[inline]
fn toast_msg_width(card_w: f32, is_toast: bool) -> f32 {
    let modern_ui = VscPalette::current().modern_ui;
    let pad_x = if modern_ui { 4.0 } else { 10.0 };
    // `notificationsList.css`: icon `16px` + `4px` left/right margins (`24px`), plus micro toolbar.
    let right_btns_w = if is_toast { 60.0 } else { 22.0 };
    (card_w - 2.0 - pad_x - 24.0 - right_btns_w).max(120.0)
}

/// Estimates card height deterministically from content so the bottom-right stack anchors cleanly
/// without ever overflowing over the Status Bar.
#[must_use]
pub fn estimate_card_height(item: &NotificationItem, card_w: f32) -> f32 {
    let modern_ui = VscPalette::current().modern_ui;
    let pad_y = if modern_ui { 16.0 } else { 20.0 };
    let text_w = toast_msg_width(card_w, true);
    let chars_per_line = (text_w / 7.2).max(16.0) as usize;
    let lines = wrap_toast_message(&item.message, chars_per_line).len().max(1);
    let detail_h = if item.progress_message.is_some() { 18.0 } else { 0.0 };
    let links_h = if item.links.is_empty() { 0.0 } else { 18.0 };
    let progress_h = if item.progress != NotificationProgress::None { 8.0 } else { 0.0 };
    let footer_h = 26.0;
    let body_h = (lines.min(10) as f32) * 22.0;
    (pad_y + body_h + detail_h + links_h + progress_h + footer_h + 28.0).max(70.0)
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
    let visible_indices: Vec<usize> = store
        .items
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, n)| n.toast_visible)
        .take(MAX_VISIBLE_TOASTS)
        .map(|(i, _)| i)
        .collect();
    if visible_indices.is_empty() {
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
    let _is_dark = theme.is_dark;
    let modern_ui = VscPalette::current().modern_ui;
    let toast_radius = if modern_ui {
        CORNER_RADIUS_LARGE
    } else {
        CORNER_RADIUS_SMALL
    };
    let bg = notification_bg(theme);
    let border = notification_border(theme);
    // Exact `--vscode-shadow-lg: 0 0 12px rgba(0, 0, 0, 0.14)` (`notificationsToasts.css:50`, `style.css:70`).
    let shadow = Color::hex(0x000000).alpha(0.14);
    let tick = store.indeterminate_tick;

    // Render newest at bottom, older stacked upward (max 3).
    let pointer = ui.pointer();
    for idx in visible_indices {
        let item = &store.items[idx];
        let est_h = estimate_card_height(item, card_w);
        let y = (bottom_y - est_h).max(8.0);
        let id = item.id;
        let est_rect = cpui::Rect::new(x, y, card_w, est_h);
        let card_hovered = pointer.is_some_and(|(px, py)| est_rect.contains(px, py));
        // Pure-CPU has no `backdrop-filter: blur(12px)`, so use opaque `bg` to prevent sharp bleed-through.
        let card_bg = if card_hovered {
            composite_rgba_over(theme.colors.quick_input_bg, theme.colors.list_hover_bg)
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

/// Alpha-composites `.monaco-list-row:hover` (`list.hoverBackground`) directly over the opaque
/// toast surface (`notificationsDialogs.css` / `notificationsList.css`) so hovered cards match
/// live Electron `#303031` (`Dark 2026`) immediately on the hover frame.
fn composite_rgba_over(base: Rgba8, overlay: Rgba8) -> Color {
    let a = f32::from(overlay.a) / 255.0;
    let inv = 1.0 - a;
    let blend = |b: u8, o: u8| -> u8 {
        (f32::from(o) * a + f32::from(b) * inv).round().clamp(0.0, 255.0) as u8
    };
    to_cpui_color(Rgba8 {
        r: blend(base.r, overlay.r),
        g: blend(base.g, overlay.g),
        b: blend(base.b, overlay.b),
        a: 255,
    })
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
    let icon_sz = if pal.modern_ui { 14.0 } else { 16.0 };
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
            let _msg_w = toast_msg_width(card_w, is_toast);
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
                            let pri_fg = pri_btn_fg;
                            let pri_hover = if pal.modern_ui {
                                if pal.is_dark {
                                    Color::hex(0x2B7DA3) // `2026-dark.json:23` `button.hoverBackground`
                                } else {
                                    Color::hex(0x0063C1) // `2026-light.json:21` `button.hoverBackground`
                                }
                            } else {
                                pal.btn_hover_bg
                            };
                            for (a_idx, act) in item.actions.iter().enumerate() {
                                let (btn_bg, btn_fg, btn_border) = if act.is_primary {
                                    (accent, pri_fg, accent)
                                } else {
                                    (Color::hex(0x000000).alpha(0.0), sec_fg, sec_border)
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
