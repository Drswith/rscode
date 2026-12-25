//! Pure-CPU overlay rendering for [`VscFloatingMenu`] with left `20px` check gutter,
//! instant highlight, right-aligned shortcut label, and 2nd-level submenu placement.

use cpui::{Color, CursorIcon, Key, Place, Rect, Style, Ui};

use super::VscMenuEntry;
use crate::vsc_ui::{
    FLOATING_MENU_CHECK_GUTTER_WIDTH, FLOATING_MENU_INNER_RADIUS, FLOATING_MENU_MAX_WIDTH,
    FLOATING_MENU_MIN_WIDTH, FLOATING_MENU_OUTER_RADIUS, FLOATING_MENU_PADDING,
    FLOATING_MENU_ROW_HEIGHT, FLOATING_MENU_ROW_PAD_X, FLOATING_MENU_SEPARATOR_HEIGHT,
    STROKE_THICKNESS, VscPalette,
};

/// Explicit pure-CPU floating menu primitive for custom overlays and deterministic geometry tests.
pub struct VscFloatingMenu;

/// Rendered geometry telemetry returned by [`VscFloatingMenu::show_overlay`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VscFloatingMenuOutput {
    /// Selected item ID, if activated this frame.
    pub activated_id: Option<usize>,
    /// Outer menu container rect.
    pub menu_rect: Rect,
    /// Active 2nd-level submenu container rect, if open.
    pub submenu_rect: Option<Rect>,
    /// First item row rect (if at least one item was rendered).
    pub first_row_rect: Option<Rect>,
    /// First item's left `20px` check/icon gutter rect.
    pub first_gutter_rect: Option<Rect>,
    /// Whether the first item was actively highlighted this frame.
    pub first_row_highlighted: bool,
    /// Whether the caller should close the menu (`Escape`, click-outside, or item selection).
    pub should_close: bool,
}

impl VscFloatingMenu {
    /// Renders an open floating menu at `anchor` inside `ui.overlay`.
    pub fn show_overlay(
        ui: &mut Ui<'_>,
        anchor: (f32, f32),
        entries: &[VscMenuEntry],
        focused_idx: usize,
        open_submenu_idx: Option<usize>,
        submenu_focused_idx: usize,
    ) -> VscFloatingMenuOutput {
        let pal = VscPalette::from_ui(ui);
        let (win_w, win_h) = ui.window_size();
        let est_w = estimate_menu_width(entries);
        let est_h = estimate_menu_height(entries);
        let x = anchor.0.clamp(2.0, (win_w - est_w - 2.0).max(2.0));
        let y = anchor.1.clamp(2.0, (win_h - est_h - 2.0).max(2.0));

        let mut activated_id = None;
        let mut first_row_rect = None;
        let mut first_gutter_rect = None;
        let mut first_row_highlighted = false;
        let mut submenu_anchor: Option<(usize, (f32, f32))> = None;
        let mut submenu_rect: Option<Rect> = None;

        let (_, menu_resp) = ui
            .overlay(Place::At(x, y))
            .min_w(FLOATING_MENU_MIN_WIDTH)
            .max_w(FLOATING_MENU_MAX_WIDTH)
            .p(FLOATING_MENU_PADDING)
            .bg(pal.menu_bg)
            .border(STROKE_THICKNESS, pal.menu_border)
            .rounded(FLOATING_MENU_OUTER_RADIUS)
            .shadow(12, 4, Color::hex(0x000000).alpha(0.32))
            .children_with_response(|ui| {
                for (idx, entry) in entries.iter().enumerate() {
                    let row_out = render_menu_entry(ui, entry, idx == focused_idx, &pal);
                    if first_row_rect.is_none() && matches!(entry, VscMenuEntry::Item { .. }) {
                        first_row_rect = row_out.row_rect;
                        first_gutter_rect = row_out.gutter_rect;
                        first_row_highlighted = row_out.highlighted;
                    }
                    if let Some(id) = row_out.activated_id {
                        activated_id = Some(id);
                    }
                    let wants_sub = row_out.hovered
                        && matches!(entry, VscMenuEntry::Submenu { disabled: false, .. });
                    if (wants_sub || (open_submenu_idx == Some(idx) && submenu_anchor.is_none()))
                        && let Some(r) = row_out.row_rect
                    {
                        submenu_anchor = Some((idx, (r.x + r.w + 2.0, r.y - FLOATING_MENU_PADDING)));
                    }
                }
            });

        if let Some((sub_idx, sub_pos)) = submenu_anchor
            && let Some(VscMenuEntry::Submenu { children, disabled: false, .. }) =
                entries.get(sub_idx)
        {
            let sub_w = estimate_menu_width(children);
            let sub_h = estimate_menu_height(children);
            let sx = if sub_pos.0 + sub_w > win_w - 2.0 {
                (menu_resp.rect().x - sub_w - 2.0).max(2.0)
            } else {
                sub_pos.0
            };
            let sy = sub_pos.1.clamp(2.0, (win_h - sub_h - 2.0).max(2.0));
            let (_, sub_resp) = ui
                .overlay(Place::At(sx, sy))
                .min_w(FLOATING_MENU_MIN_WIDTH)
                .max_w(FLOATING_MENU_MAX_WIDTH)
                .p(FLOATING_MENU_PADDING)
                .bg(pal.menu_bg)
                .border(STROKE_THICKNESS, pal.menu_border)
                .rounded(FLOATING_MENU_OUTER_RADIUS)
                .shadow(12, 4, Color::hex(0x000000).alpha(0.32))
                .children_with_response(|ui| {
                    for (c_idx, child) in children.iter().enumerate() {
                        let out = render_menu_entry(ui, child, c_idx == submenu_focused_idx, &pal);
                        if let Some(id) = out.activated_id {
                            activated_id = Some(id);
                        }
                    }
                });
            submenu_rect = Some(sub_resp.rect());
        }

        let should_close = activated_id.is_some() || ui.take_key(Key::Escape);
        VscFloatingMenuOutput {
            activated_id,
            menu_rect: menu_resp.rect(),
            submenu_rect,
            first_row_rect,
            first_gutter_rect,
            first_row_highlighted,
            should_close,
        }
    }
}

struct RowRenderOutcome {
    activated_id: Option<usize>,
    row_rect: Option<Rect>,
    gutter_rect: Option<Rect>,
    hovered: bool,
    highlighted: bool,
}

fn render_menu_entry(
    ui: &mut Ui<'_>,
    entry: &VscMenuEntry,
    keyboard_focused: bool,
    pal: &VscPalette,
) -> RowRenderOutcome {
    match entry {
        VscMenuEntry::Separator => {
            ui.container(Style::row().w_fill().py(4).px(8).items_center())
                .children(|ui| {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(FLOATING_MENU_SEPARATOR_HEIGHT)
                            .bg(pal.menu_sep),
                    );
                });
            RowRenderOutcome {
                activated_id: None,
                row_rect: None,
                gutter_rect: None,
                hovered: false,
                highlighted: false,
            }
        }
        VscMenuEntry::Item {
            id,
            label,
            shortcut,
            checked,
            disabled,
            danger,
        } => {
            let pointer = ui.pointer();
            let mut gutter_rect = None;
            let base = Style::row()
                .w_fill()
                .h(FLOATING_MENU_ROW_HEIGHT)
                .px(FLOATING_MENU_ROW_PAD_X)
                .gap(4)
                .rounded(FLOATING_MENU_INNER_RADIUS)
                .items_center();
            let styled = if keyboard_focused && !*disabled {
                base.bg(pal.menu_sel_bg)
            } else {
                base
            };
            let (_, resp) = ui
                .container(styled)
                .hover(|s| if *disabled { s } else { s.bg(pal.menu_sel_bg) })
                .children_with_response(|ui| {
                    let fg = if *disabled {
                        pal.muted_fg
                    } else if keyboard_focused {
                        pal.menu_sel_fg
                    } else if *danger {
                        pal.danger_fg
                    } else {
                        pal.menu_fg
                    };
                    let sc_fg = if keyboard_focused && !*disabled {
                        pal.menu_sel_fg
                    } else {
                        pal.muted_fg
                    };

                    let (_, g_resp) = ui
                        .container(
                            Style::row()
                                .w(FLOATING_MENU_CHECK_GUTTER_WIDTH)
                                .h(FLOATING_MENU_ROW_HEIGHT)
                                .center(),
                        )
                        .children_with_response(|ui| {
                            if *checked {
                                ui.text("✓").text_size(12).text_color(fg);
                            }
                        });
                    gutter_rect = Some(g_resp.rect());

                    ui.container(Style::row().w_fill().items_center())
                        .children(|ui| {
                            ui.text(label.as_str()).text_size(13).truncate().text_color(fg);
                        });
                    if let Some(sc) = shortcut.as_deref() {
                        ui.container(Style::row().pl(12).items_center())
                            .children(|ui| {
                                ui.text(sc).text_size(12).text_color(sc_fg);
                            });
                    }
                });
            let hovered = resp.hovered()
                || pointer.is_some_and(|(px, py)| resp.rect().contains(px, py));
            if hovered && !*disabled {
                ui.set_cursor(CursorIcon::Pointer);
            }
            let activated_id = if !*disabled && resp.clicked() {
                Some(*id)
            } else {
                None
            };
            RowRenderOutcome {
                activated_id,
                row_rect: Some(resp.rect()),
                gutter_rect,
                hovered,
                highlighted: !*disabled && (keyboard_focused || hovered),
            }
        }
        VscMenuEntry::Submenu { label, disabled, .. } => {
            let base = Style::row()
                .w_fill()
                .h(FLOATING_MENU_ROW_HEIGHT)
                .px(FLOATING_MENU_ROW_PAD_X)
                .gap(4)
                .rounded(FLOATING_MENU_INNER_RADIUS)
                .items_center();
            let styled = if keyboard_focused && !*disabled {
                base.bg(pal.menu_sel_bg)
            } else {
                base
            };
            let (_, resp) = ui
                .container(styled)
                .hover(|s| if *disabled { s } else { s.bg(pal.menu_sel_bg) })
                .children_with_response(|ui| {
                    let fg = if *disabled {
                        pal.muted_fg
                    } else if keyboard_focused {
                        pal.menu_sel_fg
                    } else {
                        pal.menu_fg
                    };
                    ui.container(
                        Style::row()
                            .w(FLOATING_MENU_CHECK_GUTTER_WIDTH)
                            .h(FLOATING_MENU_ROW_HEIGHT),
                    );
                    ui.container(Style::row().w_fill().items_center())
                        .children(|ui| {
                            ui.text(label.as_str()).text_size(13).truncate().text_color(fg);
                        });
                    ui.text("▸").text_size(12).text_color(fg);
                });
            let hovered = resp.hovered();
            if hovered && !*disabled {
                ui.set_cursor(CursorIcon::Pointer);
            }
            RowRenderOutcome {
                activated_id: None,
                row_rect: Some(resp.rect()),
                gutter_rect: None,
                hovered,
                highlighted: !*disabled && (keyboard_focused || hovered),
            }
        }
    }
}

fn estimate_menu_width(entries: &[VscMenuEntry]) -> f32 {
    let max_chars = entries
        .iter()
        .map(|e| match e {
            VscMenuEntry::Separator => 0,
            VscMenuEntry::Item { label, shortcut, .. } => {
                label.chars().count() + shortcut.as_ref().map_or(0, |s| s.chars().count() + 4)
            }
            VscMenuEntry::Submenu { label, .. } => label.chars().count() + 3,
        })
        .max()
        .unwrap_or(16);
    (FLOATING_MENU_CHECK_GUTTER_WIDTH + 48.0 + max_chars as f32 * 7.5)
        .clamp(FLOATING_MENU_MIN_WIDTH, FLOATING_MENU_MAX_WIDTH)
}

fn estimate_menu_height(entries: &[VscMenuEntry]) -> f32 {
    let inner: f32 = entries
        .iter()
        .map(|e| match e {
            VscMenuEntry::Separator => 9.0,
            VscMenuEntry::Item { .. } | VscMenuEntry::Submenu { .. } => FLOATING_MENU_ROW_HEIGHT,
        })
        .sum();
    inner + FLOATING_MENU_PADDING * 2.0 + STROKE_THICKNESS * 2.0
}
