//! Pure-CPU overlay for the vertical action bar in base/browser/ui/menu/menu.ts.
use super::metrics::{
    FONT_SIZE, INDICATOR_PADDING, INDICATOR_SIZE, menu_position, menu_width, submenu_position,
    text_width,
};
use cpui::{Color, CursorIcon, FontKind, Key, Place, Rect, Style, Ui};

use super::{FloatingMenuState, VscMenuEntry};
use crate::vsc_ui::{
    FLOATING_MENU_CHECK_GUTTER_WIDTH, FLOATING_MENU_INNER_RADIUS, FLOATING_MENU_OUTER_RADIUS,
    FLOATING_MENU_ROW_HEIGHT, FLOATING_MENU_ROW_PAD_X, FLOATING_MENU_SEPARATOR_HEIGHT,
    FLOATING_MENU_SUBMENU_GUTTER_WIDTH, STROKE_THICKNESS, VscPalette, active_codicon_font,
    codicon_glyph,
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
    /// First item's left `26px` check/icon gutter rect.
    pub first_gutter_rect: Option<Rect>,
    /// Whether the first item was actively highlighted this frame.
    pub first_row_highlighted: bool,
    /// Whether the caller should close the menu (`Escape`, click-outside, or item selection).
    pub should_close: bool,
}

const SEPARATOR_MARGIN: f32 = 5.0;
const SEPARATOR_BLOCK_HEIGHT: f32 = 2.0 * SEPARATOR_MARGIN + FLOATING_MENU_SEPARATOR_HEIGHT;
// cpui paints borders inside the box. CSS padding/margins start inside the stroke.
const MENU_PADDING_Y: f32 = 4.0 + STROKE_THICKNESS;
const ROW_OUTER_INSET_X: f32 = FLOATING_MENU_ROW_PAD_X + STROKE_THICKNESS;

pub(super) struct MenuRenderTelemetry {
    pub(crate) hovered_idx: Option<usize>,
    pub(crate) hovered_row_rect: Option<Rect>,
    pub(crate) clicked_submenu_idx: Option<usize>,
    pub(crate) pointer_in_submenu: bool,
    pub(crate) child_hovered: Option<usize>,
    pub(crate) pointer_cursor: bool,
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
        let state = FloatingMenuState {
            anchor: Rect::new(anchor.0, anchor.1, 0., 0.),
            focused_idx,
            open_submenu_idx,
            submenu_focused_idx,
            keyboard_nav: true,
            ..FloatingMenuState::default()
        };
        Self::render(ui, entries, &state, false).0
    }

    pub(super) fn render(
        ui: &mut Ui<'_>,
        entries: &[VscMenuEntry],
        state: &FloatingMenuState,
        use_list_focus_bg: bool,
    ) -> (VscFloatingMenuOutput, MenuRenderTelemetry) {
        let immediate_submenu_hover = state.open_key.is_none();
        let open_submenu_idx = state.open_submenu_idx;
        let pal = VscPalette::current();
        let (win_w, win_h) = ui.window_size();
        let intrinsic_w = menu_width(ui, entries);
        let est_w = intrinsic_w.round();
        let est_h = menu_height(entries);
        let (x, y) = menu_position(
            state.anchor,
            (est_w, est_h),
            (win_w, win_h),
            state.horizontal,
        );
        let pointer = ui.pointer();
        let row_w = (est_w - 2.0 * ROW_OUTER_INSET_X).max(0.0);
        let row_x = x + ROW_OUTER_INSET_X;
        let esc_pressed = ui.take_key(Key::Escape);

        let pointer_nav = !state.keyboard_nav || immediate_submenu_hover;
        let mut activated_id = None;
        let mut first_row_rect = None;
        let mut first_gutter_rect = None;
        let mut first_row_highlighted = false;
        let mut submenu_anchor: Option<(usize, (f32, f32))> = None;
        let mut submenu_rect: Option<Rect> = None;
        let mut hovered_idx: Option<usize> = None;
        let mut hovered_row_rect: Option<Rect> = None;
        let mut clicked_submenu_idx: Option<usize> = None;
        let mut pointer_in_submenu = false;
        let mut child_hovered = None;
        let root_pointer =
            pointer.filter(|&(x, y)| !state.last_submenu_rect.is_some_and(|r| r.contains(x, y)));

        // contextMenuHandler.ts:74–87 places an invisible mouse blocker behind the menu.
        if state.open_key.is_some() {
            ui.overlay(Place::At(0., 0.))
                .w(win_w)
                .h(win_h)
                .children(|_| {});
        }

        let bounds = Rect::new(x, y, est_w, est_h);
        let glass = state.open_key.is_some() && !use_list_focus_bg;
        let menu_resp = menu_overlay(ui, bounds, glass, false, &pal, |ui| {
            let mut cur_y = y + MENU_PADDING_Y;
            for (idx, entry) in entries.iter().enumerate() {
                let est_row = Rect::new(row_x, cur_y, row_w, FLOATING_MENU_ROW_HEIGHT);
                let parent_sub_locked = state.in_submenu && open_submenu_idx == Some(idx);
                let row_out = render_menu_entry(
                    ui,
                    entry,
                    state.keyboard_nav && idx == state.focused_idx && !state.in_submenu,
                    parent_sub_locked,
                    est_row,
                    root_pointer,
                    pointer_nav,
                    &pal,
                    use_list_focus_bg,
                    state.focus_visible,
                );
                cur_y += if matches!(entry, VscMenuEntry::Separator) {
                    SEPARATOR_BLOCK_HEIGHT
                } else {
                    FLOATING_MENU_ROW_HEIGHT
                };
                if row_out.hovered {
                    hovered_idx = Some(idx);
                    hovered_row_rect = row_out.row_rect;
                }
                if row_out.clicked_submenu {
                    clicked_submenu_idx = Some(idx);
                }
                if first_row_rect.is_none() && matches!(entry, VscMenuEntry::Item { .. }) {
                    first_row_rect = row_out.row_rect;
                    first_gutter_rect = row_out.gutter_rect;
                    first_row_highlighted = row_out.highlighted;
                }
                if let Some(id) = row_out.activated_id {
                    activated_id = Some(id);
                }
                let wants_sub = immediate_submenu_hover
                    && row_out.hovered
                    && matches!(
                        entry,
                        VscMenuEntry::Submenu {
                            disabled: false,
                            ..
                        }
                    );
                if (wants_sub || (open_submenu_idx == Some(idx) && submenu_anchor.is_none()))
                    && let Some(r) = row_out.row_rect
                {
                    submenu_anchor = Some((
                        idx,
                        (
                            // menu.ts:1359 uses the action's fractional DOMRect right edge.
                            x + intrinsic_w - STROKE_THICKNESS,
                            r.y - (MENU_PADDING_Y - STROKE_THICKNESS),
                        ),
                    ));
                }
            }
        });

        if let Some((sub_idx, sub_pos)) = submenu_anchor
            && let Some(VscMenuEntry::Submenu {
                children,
                disabled: false,
                ..
            }) = entries.get(sub_idx)
        {
            let sub_w = menu_width(ui, children).round();
            let sub_h = menu_height(children);
            let (sx, sy) = submenu_position(
                sub_pos,
                x + STROKE_THICKNESS,
                (sub_w, sub_h),
                (win_w, win_h),
            );
            let sub_row_x = sx + ROW_OUTER_INSET_X;
            let sub_row_w = (sub_w - 2.0 * ROW_OUTER_INSET_X).max(0.0);
            let sub_bounds = Rect::new(sx, sy, sub_w, sub_h);
            let sub_resp = menu_overlay(ui, sub_bounds, glass, true, &pal, |ui| {
                let mut cur_y = sy + MENU_PADDING_Y;
                for (c_idx, child) in children.iter().enumerate() {
                    let est_row = Rect::new(sub_row_x, cur_y, sub_row_w, FLOATING_MENU_ROW_HEIGHT);
                    let out = render_menu_entry(
                        ui,
                        child,
                        state.keyboard_nav && c_idx == state.submenu_focused_idx,
                        false,
                        est_row,
                        pointer,
                        pointer_nav,
                        &pal,
                        use_list_focus_bg,
                        false,
                    );
                    cur_y += if matches!(child, VscMenuEntry::Separator) {
                        SEPARATOR_BLOCK_HEIGHT
                    } else {
                        FLOATING_MENU_ROW_HEIGHT
                    };
                    if out.hovered {
                        child_hovered = Some(c_idx);
                    }
                    if let Some(id) = out.activated_id {
                        activated_id = Some(id);
                    }
                }
            });
            let raw_sr = sub_resp.rect();
            let sr = if raw_sr.w > 0.0 && raw_sr.h > 0.0 {
                raw_sr
            } else {
                sub_bounds
            };
            pointer_in_submenu = pointer.is_some_and(|(px, py)| sr.contains(px, py));
            submenu_rect = Some(sr);
        }

        let pointer_cursor = if pointer_in_submenu {
            child_hovered.is_some()
        } else {
            hovered_idx.is_some()
        };
        if pointer_cursor {
            ui.set_cursor(CursorIcon::Pointer);
        }
        let should_close = activated_id.is_some() || esc_pressed || !ui.window_focused();
        if should_close {
            super::record_close_hover_pointer(pointer);
            ui.request_repaint();
        }
        let raw_mr = menu_resp.rect();
        let mr = if raw_mr.w > 0.0 && raw_mr.h > 0.0 {
            raw_mr
        } else {
            bounds
        };
        (
            VscFloatingMenuOutput {
                activated_id,
                menu_rect: mr,
                submenu_rect,
                first_row_rect,
                first_gutter_rect,
                first_row_highlighted,
                should_close,
            },
            MenuRenderTelemetry {
                hovered_idx,
                hovered_row_rect,
                clicked_submenu_idx,
                pointer_in_submenu,
                child_hovered,
                pointer_cursor,
            },
        )
    }
}

// menu.ts:1515,1740 and style.css:70 specify a single large shadow.
fn menu_overlay<'a>(
    ui: &mut Ui<'a>,
    rect: Rect,
    glass: bool,
    submenu: bool,
    pal: &VscPalette,
    rows: impl FnOnce(&mut Ui<'a>),
) -> cpui::Response {
    ui.overlay(Place::At(rect.x, rect.y))
        .w(rect.w)
        .children_with_response(|ui| {
            super::shadow::paint(ui, rect, pal.widget_shadow.alpha(0.14), submenu);
            ui.container(
                Style::column()
                    .w_fill()
                    .py(MENU_PADDING_Y)
                    .bg(pal.menu_bg)
                    .border(STROKE_THICKNESS, pal.menu_border)
                    .rounded(FLOATING_MENU_OUTER_RADIUS),
            )
            .children(|ui| {
                if glass && pal.modern_ui {
                    super::glass::paint(ui, rect);
                }
                rows(ui);
            });
        })
        .1
}

#[derive(Default)]
struct RowRenderOutcome {
    activated_id: Option<usize>,
    row_rect: Option<Rect>,
    gutter_rect: Option<Rect>,
    hovered: bool,
    clicked_submenu: bool,
    highlighted: bool,
}

fn menu_text(ui: &mut Ui<'_>, text: &str, color: Color) {
    let font = crate::vsc_ui::system_font::system_font();
    ui.text(text)
        .font(font.kind)
        .letter_spacing(font.letter_spacing)
        .text_size(font.size)
        .truncate()
        .text_color(color);
}

fn render_codicon_or_fallback(
    ui: &mut Ui<'_>,
    name: &str,
    fallback: &str,
    size: f32,
    color: Color,
) {
    let font = active_codicon_font();
    if let Some(ch) = codicon_glyph(name)
        && font != FontKind::Ui
    {
        ui.text(ch)
            .font(font)
            .text_size(size)
            .text_color(crate::vsc_ui::codicon_ink(color));
    } else {
        ui.text(fallback).text_size(size).text_color(color);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_menu_entry(
    ui: &mut Ui<'_>,
    entry: &VscMenuEntry,
    keyboard_focused: bool,
    parent_sub_locked: bool,
    prehit_rect: Rect,
    pointer: Option<(f32, f32)>,
    pointer_nav: bool,
    pal: &VscPalette,
    use_list_focus_bg: bool,
    focus_visible: bool,
) -> RowRenderOutcome {
    // menu.ts:1553,1899 — the action-item receives the full row. Only its
    // painted action-menu-item child has horizontal margins.
    let (label, disabled, item) = match entry {
        VscMenuEntry::Separator => {
            ui.container(Style::row().w_fill().py(SEPARATOR_MARGIN))
                .children(|ui| {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(FLOATING_MENU_SEPARATOR_HEIGHT)
                            .bg(pal.menu_sep),
                    );
                });
            return RowRenderOutcome::default();
        }
        VscMenuEntry::Item {
            id,
            label,
            shortcut,
            checked,
            disabled,
            ..
        } => (label, *disabled, Some((*id, shortcut.as_deref(), *checked))),
        VscMenuEntry::Submenu {
            label, disabled, ..
        } => (label, *disabled, None),
    };
    let hit = prehit_rect.inset(-FLOATING_MENU_ROW_PAD_X, 0.);
    let hovered = !disabled && pointer.is_some_and(|(x, y)| hit.contains(x, y));
    let highlighted =
        !disabled && (keyboard_focused || (pointer_nav && hovered) || parent_sub_locked);
    // defaultStyles.ts:242–250 uses list hover colors for all focused actions.
    let (bg, fg) = if use_list_focus_bg && highlighted {
        (pal.list_focus_bg, pal.list_focus_fg)
    } else {
        (
            pal.hover_bg,
            if disabled {
                pal.disabled_fg
            } else {
                pal.menu_fg
            },
        )
    };
    let outlined = highlighted
        && !use_list_focus_bg
        && pal.modern_ui
        && (parent_sub_locked || focus_visible || keyboard_focused);
    let base = Style::row()
        .w_fill()
        .h(FLOATING_MENU_ROW_HEIGHT)
        .rounded(FLOATING_MENU_INNER_RADIUS)
        .items_center();
    let styled = if highlighted { base.bg(bg) } else { base };

    let (_, resp) = ui
        .container(Style::row().w_fill().px(STROKE_THICKNESS))
        .children(|ui| {
            ui.container(Style::row().w_fill().px(FLOATING_MENU_ROW_PAD_X))
                .children_with_response(|ui| {
                    ui.container(styled).children(|ui| {
                        if outlined {
                            super::outline::paint(ui, pal.menu_sel_border);
                        }
                        let gutter = if use_list_focus_bg {
                            4.
                        } else {
                            FLOATING_MENU_CHECK_GUTTER_WIDTH
                        };
                        ui.container(Style::row().w(gutter).h(FLOATING_MENU_ROW_HEIGHT).center())
                            .children(|ui| {
                                if !use_list_focus_bg && matches!(item, Some((_, _, true))) {
                                    render_codicon_or_fallback(
                                        ui,
                                        "check",
                                        "✓",
                                        FONT_SIZE,
                                        pal.menu_fg,
                                    );
                                }
                            });
                        ui.container(Style::row().w_fill().items_center())
                            .children(|ui| menu_text(ui, label, fg));
                        match item {
                            Some((_, Some(sc), _)) => {
                                let width = text_width(ui, sc);
                                let sc_fg = if disabled {
                                    pal.menu_fg.alpha(0.4)
                                } else if highlighted {
                                    fg
                                } else {
                                    pal.menu_fg.alpha(0.7)
                                };
                                ui.container(
                                    Style::row()
                                        .w(width + 2.0 * FLOATING_MENU_CHECK_GUTTER_WIDTH)
                                        .px(FLOATING_MENU_CHECK_GUTTER_WIDTH)
                                        .items_center(),
                                )
                                .children(|ui| {
                                    let font = crate::vsc_ui::system_font::system_font();
                                    ui.text(sc)
                                        .font(font.kind)
                                        .letter_spacing(font.letter_spacing)
                                        .w(width.ceil())
                                        .text_size(font.size)
                                        .truncate()
                                        .text_color(sc_fg);
                                });
                            }
                            Some(_) => {}
                            None => {
                                // menu.ts:1673–1682,1953 — 1.8em padding and -20px ::before margin.
                                let pr = INDICATOR_PADDING - FLOATING_MENU_SUBMENU_GUTTER_WIDTH;
                                ui.container(
                                    Style::row()
                                        .w(INDICATOR_SIZE + pr)
                                        .pr(pr)
                                        .h(FLOATING_MENU_ROW_HEIGHT)
                                        .items_center()
                                        .justify_end(),
                                )
                                .children(|ui| {
                                    render_codicon_or_fallback(
                                        ui,
                                        "chevron-right",
                                        "›",
                                        INDICATOR_SIZE,
                                        fg.alpha(if disabled { 0.4 } else { 0.7 }),
                                    );
                                });
                            }
                        }
                    });
                })
        });
    let clicked = !disabled && resp.clicked();
    RowRenderOutcome {
        activated_id: item.filter(|_| clicked).map(|(id, ..)| id),
        row_rect: Some(prehit_rect),
        gutter_rect: (!use_list_focus_bg).then(|| super::floating_menu_check_gutter_rect(hit)),
        hovered,
        clicked_submenu: item.is_none() && clicked,
        highlighted,
    }
}

fn menu_height(entries: &[VscMenuEntry]) -> f32 {
    let inner: f32 = entries
        .iter()
        .map(|e| match e {
            VscMenuEntry::Separator => SEPARATOR_BLOCK_HEIGHT,
            VscMenuEntry::Item { .. } | VscMenuEntry::Submenu { .. } => FLOATING_MENU_ROW_HEIGHT,
        })
        .sum();
    inner + MENU_PADDING_Y * 2.0
}
