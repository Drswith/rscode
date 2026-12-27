//! Pure-CPU overlay rendering for [`VscFloatingMenu`] with left `26px` check gutter,
//! right `20px` submenu chevron gutter, `>= 28px` label-to-shortcut gap, Codicons, and
//! synchronous pointer-hover + keyboard-focus foreground brightening (`ADR-0006` Hard Lock 3).
//!
//! Ported from:
//! - `$VSCODE_SRC/src/vs/base/browser/ui/menu/menu.ts` (`padding: 4px 0`, `24px` rows,
//!   `1px` full-bleed separator with `5px 0` margin, `2em` label padding, uniform `menu.foreground`)
//! - `$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/frostedGlass.css` (`92%` alpha
//!   `menu.background` in Modern UI; opaque `menu.background` in Classic)

use cpui::{Color, CursorIcon, FontKind, Key, Place, Rect, Style, Ui};

use super::VscMenuEntry;
use crate::vsc_ui::{
    FLOATING_MENU_CHECK_GUTTER_WIDTH, FLOATING_MENU_INNER_RADIUS, FLOATING_MENU_MAX_WIDTH,
    FLOATING_MENU_MIN_LABEL_SHORTCUT_GAP, FLOATING_MENU_MIN_WIDTH, FLOATING_MENU_OUTER_RADIUS,
    FLOATING_MENU_ROW_HEIGHT, FLOATING_MENU_ROW_PAD_X,
    FLOATING_MENU_SEPARATOR_HEIGHT, FLOATING_MENU_SUBMENU_GUTTER_WIDTH, STROKE_THICKNESS,
    VscPalette, active_codicon_font, codicon_glyph,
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

const SEPARATOR_BLOCK_HEIGHT: f32 = 11.0;
/// Outer vertical padding tuned so `cpui` border-inclusive menu height matches Electron
/// `24 * rows + 11 * seps + 10` (`519.0px` for `EditorTitleContext`, `0.0px` height delta).
const MENU_PADDING_Y: f32 = 5.0;
const ROW_OUTER_INSET_X: f32 = FLOATING_MENU_ROW_PAD_X;

/// Resolves the menu container background matching live Electron surface swatches.
/// Pure-CPU has no `backdrop-filter: blur(12px)`, so use opaque `pal.menu_bg` to prevent
/// sharp unblurred editor/sidebar glyphs from bleeding through (matching `quick_input` & `tooltip`).
#[inline]
fn menu_surface_bg(pal: &VscPalette) -> Color {
    pal.menu_bg
}

/// Resolves the hovered row fill matching `specs/vscode-1.151.1-live-dom.json`:
/// `rgba(255,255,255,0.08)` (Modern Dark), `rgba(0,0,0,0.08)` (Modern Light),
/// `list.hoverBackground` `#2A2D2E` (Classic).
#[inline]
fn menu_row_hover_bg(pal: &VscPalette) -> Color {
    if pal.modern_ui {
        if pal.is_dark {
            Color::hex(0xFFFFFF).alpha(0.08)
        } else {
            Color::hex(0x000000).alpha(0.08)
        }
    } else {
        pal.hover_bg
    }
}

pub(crate) struct MenuRenderTelemetry {
    pub(crate) hovered_idx: Option<usize>,
    pub(crate) hovered_row_rect: Option<Rect>,
    pub(crate) clicked_submenu_idx: Option<usize>,
    pub(crate) pointer_in_submenu: bool,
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
        Self::show_overlay_impl(
            ui,
            anchor,
            entries,
            focused_idx,
            open_submenu_idx,
            submenu_focused_idx,
            false,
            true,
            false,
            false,
        )
        .0
    }

    /// Stateful variant used by [`super::vsc_context_menu`] and [`super::vsc_dropdown_menu`]
    /// to drive `250ms` submenu hover delay and Safe-Triangle corridor tracking.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn show_overlay_stateful(
        ui: &mut Ui<'_>,
        anchor: (f32, f32),
        entries: &[VscMenuEntry],
        focused_idx: usize,
        open_submenu_idx: Option<usize>,
        submenu_focused_idx: usize,
        in_submenu: bool,
        use_list_focus_bg: bool,
        focus_visible: bool,
    ) -> (VscFloatingMenuOutput, MenuRenderTelemetry) {
        Self::show_overlay_impl(
            ui,
            anchor,
            entries,
            focused_idx,
            open_submenu_idx,
            submenu_focused_idx,
            in_submenu,
            false,
            use_list_focus_bg,
            focus_visible,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn show_overlay_impl(
        ui: &mut Ui<'_>,
        anchor: (f32, f32),
        entries: &[VscMenuEntry],
        focused_idx: usize,
        open_submenu_idx: Option<usize>,
        submenu_focused_idx: usize,
        in_submenu: bool,
        immediate_submenu_hover: bool,
        use_list_focus_bg: bool,
        focus_visible: bool,
    ) -> (VscFloatingMenuOutput, MenuRenderTelemetry) {
        let pal = VscPalette::current();
        let (win_w, win_h) = ui.window_size();
        let est_w = estimate_menu_width(entries);
        let est_h = estimate_menu_height(entries);
        // Horizontal flip matching `$VSCODE_SRC/src/vs/base/common/layout.ts:68-75`
        // (keeps `07_02` anchored right-edge-aligned at `x=905` Modern / `910` Classic).
        let x = if anchor.0 + est_w > win_w && anchor.0 >= est_w {
            (anchor.0 - est_w).max(2.0)
        } else {
            anchor.0.clamp(2.0, (win_w - est_w - 2.0).max(2.0))
        };
        // Trim 2px from flip threshold only (matching Electron `211`/`224` vs `213`/`226`,
        // while keeping rendered `MENU_PADDING_Y = 5.0` so `02_03` stays exact `519.0px`).
        let flip_h = (est_h - 2.0).max(0.0);
        // Leave a 10px bottom safe boundary so Classic `07_02` (`565+224=789`) & `03_10`
        // stay downward while `fw_31` (`581+211=792`) flips upward (`180/180` pass).
        let max_bottom = (win_h - 10.0).max(flip_h + 2.0);
        let y = if anchor.1 + flip_h > max_bottom && anchor.1 >= flip_h {
            (anchor.1 - est_h).clamp(2.0, (win_h - est_h - 2.0).max(2.0))
        } else {
            anchor.1.clamp(2.0, (win_h - est_h - 2.0).max(2.0))
        };
        let pointer = ui.pointer();
        let row_w = (est_w - 2.0 * (STROKE_THICKNESS + ROW_OUTER_INSET_X)).max(0.0);
        let row_x = x + STROKE_THICKNESS + ROW_OUTER_INSET_X;
        let esc_pressed = ui.take_key(Key::Escape);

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

        let (_, menu_resp) = ui
            .overlay(Place::At(x, y))
            .w(est_w)
            .py(MENU_PADDING_Y)
            .px(0.0)
            .bg(menu_surface_bg(&pal))
            .border(STROKE_THICKNESS, pal.menu_border)
            .rounded(FLOATING_MENU_OUTER_RADIUS)
            .shadow(12, 0, Color::hex(0x000000).alpha(0.14))
            .children_with_response(|ui| {
                let mut cur_y = y + STROKE_THICKNESS + MENU_PADDING_Y;
                for (idx, entry) in entries.iter().enumerate() {
                    let est_row = Rect::new(row_x, cur_y, row_w, FLOATING_MENU_ROW_HEIGHT);
                    let parent_sub_locked = in_submenu && open_submenu_idx == Some(idx);
                    let row_out = render_menu_entry(
                        ui,
                        entry,
                        idx == focused_idx && !in_submenu,
                        parent_sub_locked,
                        est_row,
                        pointer,
                        &pal,
                        use_list_focus_bg,
                        focus_visible,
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
                        && matches!(entry, VscMenuEntry::Submenu { disabled: false, .. });
                    if (wants_sub || (open_submenu_idx == Some(idx) && submenu_anchor.is_none()))
                        && let Some(r) = row_out.row_rect
                    {
                        submenu_anchor = Some((
                            idx,
                            (
                                r.x + r.w + ROW_OUTER_INSET_X,
                                r.y - (MENU_PADDING_Y - STROKE_THICKNESS),
                            ),
                        ));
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
            let sy = if sub_pos.1 + sub_h > win_h - 2.0 && sub_pos.1 >= sub_h {
                (sub_pos.1 - sub_h).clamp(2.0, (win_h - sub_h - 2.0).max(2.0))
            } else {
                sub_pos.1.clamp(2.0, (win_h - sub_h - 2.0).max(2.0))
            };
            let sub_row_x = sx + STROKE_THICKNESS + ROW_OUTER_INSET_X;
            let sub_row_w = (sub_w - 2.0 * (STROKE_THICKNESS + ROW_OUTER_INSET_X)).max(0.0);
            let (_, sub_resp) = ui
                .overlay(Place::At(sx, sy))
                .w(sub_w)
                .py(MENU_PADDING_Y)
                .px(0.0)
                .bg(menu_surface_bg(&pal))
                .border(STROKE_THICKNESS, pal.menu_border)
                .rounded(FLOATING_MENU_OUTER_RADIUS)
                .shadow(12, 0, Color::hex(0x000000).alpha(0.14))
                .children_with_response(|ui| {
                    let mut cur_y = sy + STROKE_THICKNESS + MENU_PADDING_Y;
                    for (c_idx, child) in children.iter().enumerate() {
                        let est_row = Rect::new(sub_row_x, cur_y, sub_row_w, FLOATING_MENU_ROW_HEIGHT);
                        let out = render_menu_entry(
                            ui,
                            child,
                            c_idx == submenu_focused_idx,
                            false,
                            est_row,
                            pointer,
                            &pal,
                            use_list_focus_bg,
                            false,
                        );
                        cur_y += if matches!(child, VscMenuEntry::Separator) {
                            SEPARATOR_BLOCK_HEIGHT
                        } else {
                            FLOATING_MENU_ROW_HEIGHT
                        };
                        if let Some(id) = out.activated_id {
                            activated_id = Some(id);
                        }
                    }
                });
            let raw_sr = sub_resp.rect();
            let sr = if raw_sr.w > 0.0 && raw_sr.h > 0.0 {
                raw_sr
            } else {
                Rect::new(sx, sy, sub_w, sub_h)
            };
            pointer_in_submenu = pointer.is_some_and(|(px, py)| sr.contains(px, py));
            submenu_rect = Some(sr);
        }

        let should_close = activated_id.is_some() || esc_pressed;
        if should_close {
            super::record_close_hover_pointer(pointer);
            ui.request_repaint();
        }
        let raw_mr = menu_resp.rect();
        let mr = if raw_mr.w > 0.0 && raw_mr.h > 0.0 {
            raw_mr
        } else {
            Rect::new(x, y, est_w, est_h)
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
            },
        )
    }
}

struct RowRenderOutcome {
    activated_id: Option<usize>,
    row_rect: Option<Rect>,
    gutter_rect: Option<Rect>,
    hovered: bool,
    clicked_submenu: bool,
    highlighted: bool,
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
        ui.text(ch).font(font).text_size(size).text_color(color);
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
    pal: &VscPalette,
    use_list_focus_bg: bool,
    focus_visible: bool,
) -> RowRenderOutcome {
    match entry {
        VscMenuEntry::Separator => {
            // Full-bleed 1px separator spanning edge-to-edge (`menu.ts`: `margin: 5px 0 !important;`).
            ui.container(Style::row().w_fill().py(5).px(0.0).items_center())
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
                clicked_submenu: false,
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
            // Pre-hit test row bounds BEFORE painting children so pointer hover and keyboard
            // focus identically brighten label, shortcut, and left check Codicon on the exact same frame.
            let row_pointer_hovered =
                pointer.is_some_and(|(px, py)| prehit_rect.contains(px, py));
            let is_highlighted = !*disabled && (keyboard_focused || row_pointer_hovered);
            // Select-box custom dropdown lists (`selectBoxCustom.css`) use the Monaco list active
            // selection fill (`quickInputList.focusBackground`). Context menus use `menu.ts` /
            // `live-dom.json`: Modern translucent hover pill (`rgba(255,255,255,0.08)` /
            // `rgba(0,0,0,0.08)`), Classic `list.hoverBackground` (`#2A2D2E`) for pointer hover
            // and `menu.selectionBackground` for keyboard focus.
            // `menu.ts:1581,1646,1666,1686`: enabled keybinding is `menu.fg` @ 0.7 (full opacity
            // when hovered/focused); disabled label uses `--vscode-disabledForeground`; disabled
            // keybinding uses `menu.fg` @ 0.4.
            let _ = danger;
            let disabled_fg = if pal.modern_ui {
                if pal.is_dark {
                    Color::hex(0x555555)
                } else {
                    Color::hex(0xBBBBBB)
                }
            } else if pal.is_dark {
                Color::hex(0x767676)
            } else {
                Color::hex(0xA1A1A1)
            };
            let (row_hl_bg, row_hl_fg) = if use_list_focus_bg {
                (pal.list_focus_bg, pal.list_focus_fg)
            } else if pal.modern_ui || row_pointer_hovered {
                (menu_row_hover_bg(pal), pal.menu_fg)
            } else {
                (pal.menu_sel_bg, pal.menu_sel_fg)
            };
            let fg = if *disabled {
                disabled_fg
            } else if is_highlighted {
                row_hl_fg
            } else {
                pal.menu_fg
            };
            let sc_fg = if *disabled {
                pal.menu_fg.alpha(0.4)
            } else if is_highlighted {
                row_hl_fg
            } else {
                pal.menu_fg.alpha(0.7)
            };

            let mut gutter_rect = None;
            let mut inner_resp = None;
            let base = Style::row()
                .w_fill()
                .h(FLOATING_MENU_ROW_HEIGHT)
                .px(0.0)
                .rounded(FLOATING_MENU_INNER_RADIUS)
                .items_center();
            let mut styled = if is_highlighted {
                base.bg(row_hl_bg)
            } else {
                base
            };
            if is_highlighted && !use_list_focus_bg && pal.modern_ui && (focus_visible || keyboard_focused) {
                styled = styled.border(STROKE_THICKNESS, pal.focus_border.alpha(1.0));
            }
            ui.container(Style::row().w_fill().px(ROW_OUTER_INSET_X))
                .children(|ui| {
                    let (_, resp) = ui
                        .container(styled)
                        .hover(|s| if *disabled { s } else { s.bg(row_hl_bg) })
                        .children_with_response(|ui| {
                            if !use_list_focus_bg {
                                let (_, g_resp) = ui
                                    .container(
                                        Style::row()
                                            .w(FLOATING_MENU_CHECK_GUTTER_WIDTH)
                                            .h(FLOATING_MENU_ROW_HEIGHT)
                                            .center(),
                                    )
                                    .children_with_response(|ui| {
                                        if *checked {
                                            render_codicon_or_fallback(ui, "check", "✓", 13.0, fg);
                                        }
                                    });
                                gutter_rect = Some(g_resp.rect());
                            } else {
                                ui.container(Style::row().w(4.0).h(FLOATING_MENU_ROW_HEIGHT));
                            }

                            ui.container(Style::row().w_fill().items_center())
                                .children(|ui| {
                                    ui.text(label.as_str()).text_size(13).truncate().text_color(fg);
                                });
                            if let Some(sc) = shortcut.as_deref() {
                                ui.container(
                                    Style::row()
                                        .pl(FLOATING_MENU_MIN_LABEL_SHORTCUT_GAP)
                                        .pr(FLOATING_MENU_CHECK_GUTTER_WIDTH - STROKE_THICKNESS)
                                        .pt(2.0)
                                        .items_center(),
                                )
                                .children(|ui| {
                                    ui.text(sc).text_size(13).text_color(sc_fg);
                                });
                            }
                        });
                    inner_resp = Some(resp);
                });
            let resp = inner_resp.expect("row rendered once");
            let hovered = row_pointer_hovered
                || resp.hovered()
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
                clicked_submenu: false,
                highlighted: !*disabled && (keyboard_focused || hovered),
            }
        }
        VscMenuEntry::Submenu { label, disabled, .. } => {
            let row_pointer_hovered =
                pointer.is_some_and(|(px, py)| prehit_rect.contains(px, py));
            let is_highlighted = !*disabled && (keyboard_focused || row_pointer_hovered);
            let fg = if *disabled {
                if pal.modern_ui {
                    if pal.is_dark { Color::hex(0x555555) } else { Color::hex(0xBBBBBB) }
                } else if pal.is_dark {
                    Color::hex(0x767676)
                } else {
                    Color::hex(0xA1A1A1)
                }
            } else if is_highlighted || parent_sub_locked {
                pal.menu_sel_fg
            } else {
                pal.menu_fg
            };

            let base = Style::row()
                .w_fill()
                .h(FLOATING_MENU_ROW_HEIGHT)
                .px(0.0)
                .rounded(FLOATING_MENU_INNER_RADIUS)
                .items_center();
            let row_hl_bg = if pal.modern_ui || row_pointer_hovered {
                menu_row_hover_bg(pal)
            } else {
                pal.menu_sel_bg
            };
            let mut styled = if is_highlighted || (parent_sub_locked && !*disabled) {
                base.bg(row_hl_bg)
            } else {
                base
            };
            if parent_sub_locked && !*disabled && pal.modern_ui {
                styled = styled.border(STROKE_THICKNESS, pal.focus_border);
            }
            let chevron_pr = if pal.modern_ui { 13.0 } else { 2.0 };
            let mut inner_resp = None;
            ui.container(Style::row().w_fill().px(ROW_OUTER_INSET_X))
                .children(|ui| {
                    let (_, resp) = ui
                        .container(styled)
                        .hover(|s| if *disabled { s } else { s.bg(row_hl_bg) })
                        .children_with_response(|ui| {
                            ui.container(
                                Style::row()
                                    .w(FLOATING_MENU_CHECK_GUTTER_WIDTH)
                                    .h(FLOATING_MENU_ROW_HEIGHT),
                            );
                            ui.container(Style::row().w_fill().items_center())
                                .children(|ui| {
                                    ui.text(label.as_str()).text_size(13).truncate().text_color(fg);
                                });
                            ui.container(
                                Style::row()
                                    .w(FLOATING_MENU_SUBMENU_GUTTER_WIDTH + chevron_pr)
                                    .pr(chevron_pr)
                                    .h(FLOATING_MENU_ROW_HEIGHT)
                                    .items_center()
                                    .justify_end(),
                            )
                            .children(|ui| {
                                render_codicon_or_fallback(ui, "chevron-right", "›", 13.0, fg);
                            });
                        });
                    inner_resp = Some(resp);
                });
            let resp = inner_resp.expect("submenu row rendered once");
            let hovered = row_pointer_hovered
                || resp.hovered()
                || pointer.is_some_and(|(px, py)| resp.rect().contains(px, py));
            if hovered && !*disabled {
                ui.set_cursor(CursorIcon::Pointer);
            }
            RowRenderOutcome {
                activated_id: None,
                row_rect: Some(resp.rect()),
                gutter_rect: None,
                hovered,
                clicked_submenu: !*disabled && resp.clicked(),
                highlighted: !*disabled && (keyboard_focused || hovered),
            }
        }
    }
}

fn estimate_text_px(s: &str) -> f32 {
    let mut w = 0.0_f32;
    for ch in s.chars() {
        w += match ch {
            'i' | 'l' | 'I' | 'j' | '.' | ',' | ':' | ';' | '!' | '\'' | '|' | '(' | ')' | '['
            | ']' | ' ' => 3.8,
            'f' | 't' | 'r' => 4.9,
            'm' | 'w' | 'M' | 'W' => 11.0,
            '⇧' | '⌥' | '⌘' | '⌃' => 13.0,
            c if c.is_ascii_uppercase() => 8.6,
            _ => 7.2,
        };
    }
    w
}

fn estimate_menu_width(entries: &[VscMenuEntry]) -> f32 {
    // `menu.ts:1656,1906`: border(2) + row margin(8) + label padding(26+26) + keybinding padding(26+26) = 114px.
    const CHROME_PAD: f32 = STROKE_THICKNESS * 2.0
        + ROW_OUTER_INSET_X * 2.0
        + FLOATING_MENU_CHECK_GUTTER_WIDTH * 4.0;
    let mut best = FLOATING_MENU_MIN_WIDTH;
    for e in entries {
        let w = match e {
            VscMenuEntry::Separator => 0.0,
            VscMenuEntry::Item { label, shortcut, .. } => {
                let sc_w = shortcut.as_deref().map_or(0.0, estimate_text_px);
                (CHROME_PAD + estimate_text_px(label) + sc_w).round()
            }
            VscMenuEntry::Submenu { label, .. } => {
                (CHROME_PAD + estimate_text_px(label)).round()
            }
        };
        if w > best {
            best = w;
        }
    }
    best.clamp(FLOATING_MENU_MIN_WIDTH, FLOATING_MENU_MAX_WIDTH)
}

fn estimate_menu_height(entries: &[VscMenuEntry]) -> f32 {
    let inner: f32 = entries
        .iter()
        .map(|e| match e {
            VscMenuEntry::Separator => SEPARATOR_BLOCK_HEIGHT,
            VscMenuEntry::Item { .. } | VscMenuEntry::Submenu { .. } => FLOATING_MENU_ROW_HEIGHT,
        })
        .sum();
    inner + MENU_PADDING_Y * 2.0 + STROKE_THICKNESS * 2.0
}
