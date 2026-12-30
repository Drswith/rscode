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
use crate::vsc_ui::{VscScrollArea, hit::visible_bounds};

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
    pub(super) highlighted: [Option<usize>; 2],
    pub(crate) hovered_idx: Option<usize>,
    pub(super) over_parent_row: bool,
    pub(crate) clicked_submenu_idx: Option<usize>,
    pub(crate) pointer_in_submenu: bool,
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
        let size = menu_size(ui, entries, state.open_key.is_some_and(|key| key.is_dropdown));
        let (x, y) = menu_position(state.anchor, size, (win_w, win_h), state.horizontal);
        let bounds = Rect::new(x, y, size.0, size.1);
        let pointer = ui.pointer();
        let esc_pressed = ui.take_key(Key::Escape);

        let pointer_nav = !state.keyboard_nav || immediate_submenu_hover;
        let mut activated_id = None;
        let mut first_row_rect = None;
        let mut first_gutter_rect = None;
        let mut first_row_highlighted = false;
        let mut submenu_rect: Option<Rect> = None;
        let mut hovered_idx: Option<usize> = None;
        let mut over_parent_row = false;
        let mut clicked_submenu_idx: Option<usize> = None;
        let mut pointer_in_submenu = false;
        let mut child_hovered = None;
        let mut highlighted = [None; 2];
        let root_pointer =
            pointer.filter(|&(x, y)| !state.last_submenu_rect.is_some_and(|r| r.contains(x, y)));

        let child_focus = if state.keyboard_nav {
            state.in_submenu
        } else {
            pointer.is_some() && root_pointer.is_none()
        };

        // contextMenuHandler.ts:74–87 places an invisible mouse blocker behind the menu.
        if state.open_key.is_some() {
            ui.overlay(Place::At(0., 0.))
                .w(win_w)
                .h(win_h)
                .children(|_| {});
        }

        let glass = state.open_key.is_some() && !use_list_focus_bg;
        let mut paint = |ui: &mut Ui<'_>, items: &[VscMenuEntry], rect: Rect, child: bool| {
            let mut submenu_anchor = None;
            let focused = if child {
                state.submenu_focused_idx
            } else {
                state.focused_idx
            };
            let ptr = if child { pointer } else { root_pointer };
            menu_overlay(
                ui,
                rect,
                glass,
                child,
                &pal,
                menu_height(items),
                |ui, offset, clip| {
                    // menu.ts:304,381. Padding keeps the last focus without becoming a row target.
                    let in_padding = ptr.is_some_and(|(x, y)| rect.contains(x, y) && !clip.contains(x, y));
                    let retained = if in_padding && (!child || state.paint.parent == open_submenu_idx) {
                        state.paint.highlighted[usize::from(child)]
                    } else {
                        None
                    };
                    let mut top = clip.y - offset;
                    for (idx, entry) in items.iter().enumerate() {
                        let row = Rect::new(
                            rect.x + ROW_OUTER_INSET_X,
                            top,
                            (rect.w - 2. * ROW_OUTER_INSET_X).max(0.),
                            FLOATING_MENU_ROW_HEIGHT,
                        );
                        top += row_height(entry);
                        let out = render_menu_entry(
                            ui,
                            entry,
                            state.keyboard_nav && idx == focused && (child || !state.in_submenu),
                            !child && child_focus && open_submenu_idx == Some(idx),
                            row,
                            clip,
                            ptr,
                            pointer_nav,
                            retained == Some(idx),
                            &pal,
                            use_list_focus_bg,
                            !child && state.focus_visible,
                        );
                        if out.highlighted && out.row_rect.is_some() {
                            highlighted[usize::from(child)] = Some(idx);
                        }
                        if let Some(id) = out.activated_id {
                            activated_id = Some(id);
                        }
                        if child {
                            if out.hovered {
                                child_hovered = Some(idx);
                            }
                            continue;
                        }
                        over_parent_row |= out.hit;
                        if out.hovered {
                            hovered_idx = Some(idx);
                        }
                        if out.clicked_submenu {
                            clicked_submenu_idx = Some(idx);
                        }
                        if first_row_rect.is_none() && matches!(entry, VscMenuEntry::Item { .. }) {
                            first_row_rect = out.row_rect;
                            first_gutter_rect = out.gutter_rect;
                            first_row_highlighted = out.highlighted;
                        }
                        if matches!(
                            entry,
                            VscMenuEntry::Submenu {
                                disabled: false,
                                ..
                            }
                        ) && ((immediate_submenu_hover && out.hovered)
                            || open_submenu_idx == Some(idx))
                            && let Some(r) = out.row_rect
                        {
                            submenu_anchor = Some((
                                idx,
                                (
                                    r.right() + FLOATING_MENU_ROW_PAD_X,
                                    r.y - (MENU_PADDING_Y - STROKE_THICKNESS),
                                ),
                            ));
                        }
                    }
                },
            );
            submenu_anchor
        };
        if let Some((sub_idx, sub_pos)) = paint(ui, entries, bounds, false)
            && let VscMenuEntry::Submenu { children, .. } = &entries[sub_idx]
        {
            let size = menu_size(ui, children, false);
            let (sx, sy) = submenu_position(sub_pos, x + STROKE_THICKNESS, size, (win_w, win_h));
            let sr = Rect::new(sx, sy, size.0, size.1);
            paint(ui, children, sr, true);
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
        (
            VscFloatingMenuOutput {
                activated_id,
                menu_rect: bounds,
                submenu_rect,
                first_row_rect,
                first_gutter_rect,
                first_row_highlighted,
                should_close,
            },
            MenuRenderTelemetry {
                highlighted,
                hovered_idx,
                over_parent_row,
                clicked_submenu_idx,
                pointer_in_submenu,
                pointer_cursor,
            },
        )
    }
}

// menu.ts:1515,1740 and style.css:70 specify a single large shadow.
fn menu_overlay(
    ui: &mut Ui<'_>,
    rect: Rect,
    glass: bool,
    submenu: bool,
    pal: &VscPalette,
    height: f32,
    rows: impl FnOnce(&mut Ui<'_>, f32, Rect),
) {
    ui.overlay(Place::At(rect.x, rect.y))
        .w(rect.w)
        .h(rect.h)
        .children(|ui| {
            super::shadow::paint(ui, rect, pal.widget_shadow.alpha(0.14), submenu);
            ui.container(
                Style::column()
                    .w_fill()
                    .h(rect.h)
                    .overflow_hidden()
                    .py(MENU_PADDING_Y)
                    .bg(pal.menu_bg)
                    .border(STROKE_THICKNESS, pal.menu_border)
                    .rounded(FLOATING_MENU_OUTER_RADIUS),
            )
            .children(|ui| {
                if glass && pal.modern_ui {
                    super::glass::paint(ui, rect);
                }
                let clip = rect.inset(0., MENU_PADDING_Y);
                if height > rect.h {
                    // cpui resolves scroll offsets before building the next frame's rows.
                    let key = ("menu-scroll", submenu);
                    let previous: Option<cpui::Response> = ui.local(key, || None);
                    let offset = previous.map_or(0., |r| ui.scroll_offset(&r));
                    let (_, scroll) = VscScrollArea::new()
                        .w_fill()
                        .h(clip.h.max(0.))
                        .children_with_response(ui, |ui| rows(ui, offset, clip));
                    ui.local_mut(key, || None, |slot| *slot = Some(scroll));
                } else {
                    rows(ui, 0., clip);
                }
            });
        });
}

#[derive(Default)]
struct RowRenderOutcome {
    activated_id: Option<usize>,
    row_rect: Option<Rect>,
    gutter_rect: Option<Rect>,
    hit: bool,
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
    clip: Rect,
    pointer: Option<(f32, f32)>,
    pointer_nav: bool,
    retained: bool,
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
    let hit = visible_bounds(prehit_rect.inset(-FLOATING_MENU_ROW_PAD_X, 0.), clip);
    let hovered = !disabled && pointer.is_some_and(|(x, y)| hit.contains(x, y));
    let highlighted =
        !disabled && (keyboard_focused || (pointer_nav && (hovered || retained)) || parent_sub_locked);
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
                                        // Only cpui's truncation check excludes the final tracking interval.
                                        .w((width - font.letter_spacing).ceil())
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
    if keyboard_focused {
        ui.scroll_into_view(&resp);
    }
    let actual = if resp.rect().w > 0. {
        resp.rect()
    } else {
        prehit_rect.inset(-FLOATING_MENU_ROW_PAD_X, 0.)
    };
    let hit = visible_bounds(actual, clip);
    let inside = pointer.is_some_and(|(x, y)| hit.contains(x, y));
    let hovered = !disabled && inside;
    let clicked = hovered && resp.clicked();
    RowRenderOutcome {
        activated_id: item.filter(|_| clicked).map(|(id, ..)| id),
        row_rect: (hit.h > 0.).then(|| actual.inset(FLOATING_MENU_ROW_PAD_X, 0.)),
        gutter_rect: (!use_list_focus_bg).then(|| super::floating_menu_check_gutter_rect(hit)),
        hit: inside,
        hovered,
        clicked_submenu: item.is_none() && clicked,
        highlighted,
    }
}

fn row_height(entry: &VscMenuEntry) -> f32 {
    if matches!(entry, VscMenuEntry::Separator) {
        SEPARATOR_BLOCK_HEIGHT
    } else {
        FLOATING_MENU_ROW_HEIGHT
    }
}

fn menu_height(entries: &[VscMenuEntry]) -> f32 {
    entries.iter().map(row_height).sum::<f32>() + MENU_PADDING_Y * 2.
}

fn menu_size(ui: &Ui<'_>, entries: &[VscMenuEntry], dropdown: bool) -> (f32, f32) {
    let (w, h) = ui.window_size();
    // menu.ts:466 limits the scrollable menu inside its two borders.
    let limit = (h - 35.).max(10.) + 2. * STROKE_THICKNESS;
    (
        menu_width(ui, entries, dropdown).round().min(w),
        menu_height(entries).min(limit).min(h),
    )
}
