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
//! Positioned `8px` (Modern) or `7px` (Classic) above the Status Bar and from the right edge,
//! stacking at most 3 cards with zero timers or heap allocations when idle.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::{Color, CursorIcon, Place, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};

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
/// Modern stack gap (one toast margin). Classic retains both margins.
pub const TOAST_STACK_GAP_PX: f32 = 4.0;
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
fn wrapped_lines(message: &str, limit: f32, fonts: &cpui::FontSystem, font: cpui::Font) -> usize {
    let measure = |s: &str| fonts.measure(font, s);
    let mut lines = 0;
    let space = measure(" ");
    for paragraph in message.split('\n') {
        lines += 1;
        let mut used = 0.0;
        for word in paragraph.split_whitespace() {
            let width = measure(word);
            if used > 0.0 && used + space + width <= limit {
                used += space + width;
                continue;
            }
            lines += usize::from(used > 0.0);
            used = width;
            // Paths and unspaced text may span more than one row.
            if width > limit {
                used = 0.0;
                fonts.clusters(font, word, cpui::TextDirection::Ltr, |cluster| {
                    if used > 0.0 && used + cluster.width > limit {
                        lines += 1;
                        used = 0.0;
                    }
                    used += cluster.width;
                });
            }
            if lines >= 10 {
                return 10;
            }
        }
    }
    lines
}

/// Estimates card height deterministically from content so the bottom-right stack anchors cleanly
/// without ever overflowing over the Status Bar.
#[must_use]
pub fn estimate_card_height(
    item: &NotificationItem,
    card_w: f32,
    fonts: &cpui::FontSystem,
    font_kinds: WorkbenchFontKinds,
) -> f32 {
    let modern_ui = VscPalette::current().modern_ui;
    // notificationsViewer.ts uses 34px compact and 42px classic rows for message and details.
    let row_height = if modern_ui { 34.0 } else { 42.0 };
    // computePreferredHeight: 10px padding, 30px severity and 30px per action with 4px overlap.
    let actions = if item.toast_visible { 2.0 } else { 1.0 }; // Close and collapse.
    let text_w = card_w - 2.0 * STROKE_THICKNESS - 10.0 - 30.0 - actions * 30.0
        + (actions - 1.0) * 4.0;
    // Match CoreText's 6-line wrap on `07_04_notification_toast_button_hover`: applying raw `-0.076px`
    // `trak` under `harfrust` pulls `(/var/folders/` onto line 1 and drops line 6 (`workspaces?`).
    // Keep measure (`:136`) and draw (`:343`) on the identical `Font::new(font_kinds.system, 13.0)`.
    let font = cpui::Font::new(font_kinds.system, 13.0);
    let lines = wrapped_lines(&item.message, text_w, fonts, font);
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
    let modern_ui = VscPalette::current().modern_ui;
    // notificationsToasts.css:6–10,42–43 and notificationsDialogs.css:68–80.
    let (inset, gap) = if modern_ui {
        (TOAST_INSET_PX, TOAST_STACK_GAP_PX)
    } else {
        (3.0 + TOAST_STACK_GAP_PX, 2.0 * TOAST_STACK_GAP_PX)
    };
    let x = store.position.x(win_w, card_w, inset);
    let mut top = store.position.top(inset);
    let status_h = if modern_ui {
        STATUS_BAR_MODERN_HEIGHT
    } else {
        STATUS_BAR_HEIGHT
    };
    let mut bottom_y = (win_h - status_h - inset).max(inset);
    let toast_radius = if modern_ui {
        CORNER_RADIUS_LARGE
    } else {
        CORNER_RADIUS_SMALL
    };
    let bg = notification_bg(theme);
    let border = to_cpui_color(theme.colors.notifications.toast_border.unwrap_or(theme.colors.widget_border));
    // Exact `--vscode-shadow-lg: 0 0 12px rgba(0, 0, 0, 0.14)` (`notificationsToasts.css:50`, `style.css:70`).
    let shadow = VscPalette::current().widget_shadow.alpha(0.14);
    let tick = store.indeterminate_tick;

    // Render newest at bottom, older stacked upward (max 3).
    let pointer = ui.pointer();
    for item in visible {
        let est_h = estimate_card_height(item, card_w, ui.font_system(), font_kinds);
        let y = top.unwrap_or((bottom_y - est_h).max(8.0));
        let id = item.id;
        let est_rect = cpui::Rect::new(x, y, card_w, est_h);
        let card_hovered = pointer.is_some_and(|(px, py)| est_rect.contains(px, py));
        // Pure-CPU has no `backdrop-filter: blur(12px)`, so use opaque `bg` to prevent sharp bleed-through.
        let card_bg = if card_hovered {
            to_cpui_color(theme.colors.list_hover_bg.composite_over(theme.colors.notification_bg().opaque()))
        } else {
            bg
        };

        let (_, card_resp) = ui
            .overlay(Place::At(x, y))
            .w(card_w)
            .h(est_h)
            .bg(bg)
            .p(STROKE_THICKNESS)
            .border(STROKE_THICKNESS, border)
            .rounded(toast_radius)
            .children_with_response(|ui| {
                // Reveal secondary actions on the message row, independently of the footer.
                let header_hovered = pointer.is_some_and(|(px, py)| {
                    px >= x && px <= x + card_w && py >= y && py <= y + (est_h - 56.0).max(28.0)
                });
                // notificationsToasts.css:49 and notificationsToasts.ts:588.
                // The inner list casts the shadow over the toast's border.
                ui.container(Style::column().fill().bg(card_bg).rounded(toast_radius)
                    .shadow(12, 0, shadow)).children(|ui| {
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
            });
        store.rects.toast_rects.push((id, card_resp.rect()));
        if let Some(y) = top.as_mut() { *y += est_h + gap; } else { bottom_y = y - gap; }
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
    let fg = to_cpui_color(theme.colors.notification_fg());
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let accent = to_cpui_color(theme.colors.button.background);
    let pri_btn_fg = to_cpui_color(theme.colors.button.foreground);
    let tokens = &theme.colors.notifications;
    let link_fg = to_cpui_color(tokens.link_fg.unwrap_or(theme.colors.text_link_fg));
    let sev_fg = match item.severity {
        NotificationSeverity::Info => to_cpui_color(tokens.info.unwrap_or(theme.colors.editor_info_fg)),
        NotificationSeverity::Warning => to_cpui_color(tokens.warning.unwrap_or(theme.colors.editor_warning_fg)),
        NotificationSeverity::Error => to_cpui_color(tokens.error.unwrap_or(theme.colors.editor_error_fg)),
    };
    let id = item.id;

    let pal = VscPalette::current();
    let (pad_x, pad_y, btn_gap) = if pal.modern_ui {
        (2.0, 6.0, 4.0)
    } else {
        (5.0, 10.0, 10.0)
    };
    let icon_fg = to_cpui_color(theme.colors.icon_fg);
    let icon_sz = if pal.modern_ui { 16.0 } else { 18.0 };
    let body_style = {
        let inset = if is_toast { 0.0 } else { STROKE_THICKNESS };
        let base = Style::column().w_fill().px(pad_x + inset).py(pad_y + inset).gap(6.0);
        if is_toast {
            base.h_fill().justify_between()
        } else {
            base
        }
    };
    ui.container(body_style)
        .children(|ui| {
            // Top row: severity icon + wrapping message + micro icon buttons.
            ui.container(Style::row().w_fill().items_start())
                .children(|ui| {
                    ui.container(Style::row().h(22).items_center()
                        .pl(if pal.modern_ui { 6 } else { 4 })
                        .pr(if pal.modern_ui { 8 } else { 4 }))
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
                                .font(font_kinds.system)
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

                    ui.container(Style::row().h(22).px(4).gap(4).items_center())
                        .children(|ui| {
                            if is_toast && show_secondary_toolbar {
                                let (_, dnd_r) = ui.key((id.0, "dnd"), |ui| {
                                    micro_icon_btn(ui, hover_bg, |ui| {
                                        render_codicon(ui, icons, font_kinds, "settings-gear", "⚙", 16.0, icon_fg);
                                    })
                                });
                                if dnd_r.clicked() {
                                    actions.toggle_dnd = true;
                                }
                            }
                            // notifications.ts: notifications with primary actions cannot collapse.
                            if is_toast && item.actions.is_empty() {
                                let (_, col_r) = ui.key((id.0, "collapse"), |ui| {
                                    micro_icon_btn(ui, hover_bg, |ui| {
                                        render_codicon(ui, icons, font_kinds, "chevron-down", "∨", 16.0, icon_fg);
                                    })
                                });
                                rects.collapse_rects.push((id, col_r.rect()));
                                if col_r.clicked() {
                                    actions.collapse_id = Some(id);
                                }
                            }

                            let (_, dis_r) = ui.key((id.0, "dismiss"), |ui| {
                                micro_icon_btn(ui, hover_bg, |ui| {
                                    render_codicon(ui, icons, font_kinds, "close", "×", 16.0, icon_fg);
                                })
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
                let track_bg = to_cpui_color(theme.colors.input_border);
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
                    // `notificationsList.css:119–121`: `.monaco-button { margin: 4px 5px; }`.
                    let btn_pb = if pal.modern_ui { 0.0 } else { 4.0 };
                    ui.container(Style::row().pr(if pal.modern_ui { 4 } else { 5 }).pb(btn_pb).gap(btn_gap).items_center())
                        .children(|ui| {
                            let sec_fg = pal.btn_secondary_fg;
                            let sec_border = if !pal.modern_ui {
                                // inputColors.ts button.secondaryBorder fallback.
                                to_cpui_color(theme.colors.foreground).alpha(0.15)
                            } else if pal.is_dark {
                                pal.input_border
                            } else {
                                pal.btn_secondary_bg
                            };
                            let pri_hover = pal.btn_hover_bg;
                            let stroke = pal.btn_border;
                            let primary_border = |bg: cpui::Color| bg.mix(stroke.alpha(1.0), stroke.a);
                            // notificationsList.css:128–132 and button.css:6–19. Keep fit-content
                            // advances until snapping each edge outwards from the right anchor.
                            let scale = 2.0 * ui.scale_factor(); // Centered labels use half-device pixels.
                            let font = cpui::Font::new(font_kinds.system, 12.0);
                            let button_width = |ui: &Ui<'_>, label: &str| {
                                (ui.font_system().measure(font, label) + 2.0 * (8.0 + STROKE_THICKNESS)) * scale
                            };
                            let mut edge: f32 = item.actions.iter().map(|a| button_width(ui, &a.label)).sum();
                            for (a_idx, act) in item.actions.iter().enumerate() {
                                let (btn_bg, btn_fg, btn_border) = if act.is_primary {
                                    (accent, pri_btn_fg, primary_border(accent))
                                } else {
                                    (pal.btn_secondary_bg, sec_fg, sec_border)
                                };
                                let left = edge.ceil();
                                edge -= button_width(ui, &act.label);
                                let width = (left - edge.ceil()) / scale;
                                let (_, br) = ui
                                    .container(
                                        Style::row()
                                            .h(26.0)
                                            .w(width)
                                            .rounded(CORNER_RADIUS_SMALL)
                                            .border(STROKE_THICKNESS, btn_border)
                                            .bg(btn_bg)
                                            .center(),
                                    )
                                    .hover(|s| {
                                        if act.is_primary {
                                            s.bg(pri_hover).border(STROKE_THICKNESS, primary_border(pri_hover))
                                        } else {
                                            s.bg(pal.btn_secondary_hover_bg)
                                        }
                                    })
                                    .children_with_response(|ui| {
                                        ui.text(act.label.as_str())
                                            .font(font_kinds.system)
                                            .text_size(12)
                                            .line_height(16)
                                            .font_normal()
                                            .text_color(btn_fg);
                                    });
                                // notificationsViewer.ts sets title: true for overflowing buttons.
                                if is_toast && !pal.modern_ui {
                                    super::action_hover::show(ui, &br, &act.label, font);
                                } else if is_toast {
                                    crate::vsc_ui::VscHoverTooltip::show_attached(
                                        ui, &br, act.label.as_str(), None::<&str>, cpui::Side::Bottom,
                                    );
                                } else {
                                    crate::vsc_ui::VscHoverTooltip::show_inner_action(ui, &br, act.label.as_str());
                                }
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

/// `--vscode-notifications-background` fallback derived from the active theme.
#[must_use]
pub fn notification_bg(theme: &ThemePackage) -> Color {
    to_cpui_color(theme.colors.notification_bg())
}

/// `--vscode-notifications-border` fallback derived from the active theme.
#[must_use]
pub fn notification_border(theme: &ThemePackage) -> Color {
    to_cpui_color(theme.colors.notifications.border.unwrap_or_else(|| theme.colors.notification_header_bg(theme.is_dark)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn count_wraps_words_unicode_and_explicit_empty_lines() {
        let fonts = cpui::FontSystem::new(&cpui::FontSet::default()).unwrap();
        let font = cpui::Font::new(crate::WorkbenchFontKinds::default().system, 13.0);
        let width = fonts.measure(font, "abc def");
        assert_eq!(super::wrapped_lines("abc def", width, &fonts, font), 1);
        assert_eq!(super::wrapped_lines("abc def", width - 1.0, &fonts, font), 2);
        let two = fonts.measure(font, "一二");
        assert_eq!(super::wrapped_lines("一二三四\n\n五", two, &fonts, font), 4);
    }
}
