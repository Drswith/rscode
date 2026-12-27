//! Dedicated VS Code `1.151.1` custom `<select>` dropdown (`selectBoxCustom.css`) (`ADR-0012`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/base/browser/ui/selectBox/selectBoxCustom.css`
//! - `src/vs/base/browser/ui/selectBox/selectBoxCustom.ts`
//!
//! Intentionally separate from `VscFloatingMenu`: flush below the trigger at the exact trigger
//! width (`320px` in Settings), `1px` border, NO left `20px` checkmark gutter, optional right-aligned
//! `"default"` tag, full-width `list.activeSelectionBackground` / `quickInputList.focusBackground`
//! highlight on the selected/focused option, and optional `1px` divider + description footer.

use std::cell::RefCell;

use cpui::{Color, CursorIcon, FontKind, Key, Place, Style, Ui};

use super::{
    SELECT_BOX_HEIGHT, SELECT_BOX_RADIUS, STROKE_THICKNESS, VscPalette, active_codicon_font,
    codicon_glyph,
};

thread_local! {
    static OPEN_SELECT: RefCell<Option<(cpui::Id, usize)>> = const { RefCell::new(None) };
}

/// Resets any open `VscSelect` dropdown state (used by deterministic tests).
pub fn reset_select_dropdown_state() {
    OPEN_SELECT.with(|s| *s.borrow_mut() = None);
}

/// Metadata for rendering an authentic VS Code `selectBoxCustom` option list.
#[derive(Clone, Copy, Debug, Default)]
pub struct VscSelectMeta<'a> {
    /// Option index tagged `"default"` right-aligned (e.g. `0` for `"off"`).
    pub default_index: Option<usize>,
    /// Optional 2-line description footer displayed beneath a `1px` divider.
    pub description: Option<&'a str>,
}

/// Locked VS Code `selectBoxCustom` dropdown (`26px` height, `4px` radius, `1px` border).
pub struct VscSelect;

impl VscSelect {
    /// Renders a dropdown select returning `true` when `selected` changes.
    pub fn show<T: Copy + Eq>(
        ui: &mut Ui<'_>,
        selected: &mut usize,
        options: &[(T, &str)],
        width: f32,
    ) -> bool {
        Self::show_detailed(ui, selected, options, width, VscSelectMeta::default())
    }

    /// Renders a `selectBoxCustom` dropdown with optional `"default"` badge and description footer.
    pub fn show_detailed<T: Copy + Eq>(
        ui: &mut Ui<'_>,
        selected: &mut usize,
        options: &[(T, &str)],
        width: f32,
        meta: VscSelectMeta<'_>,
    ) -> bool {
        let pal = VscPalette::current();
        let box_w = width.max(100.0);
        let current_label = options.get(*selected).map_or("", |&(_, label)| label);
        let box_bg = if pal.is_dark {
            Color::hex(0x313131)
        } else {
            pal.input_bg
        };
        let box_border = if pal.is_dark {
            Color::hex(0x3C3C3C)
        } else {
            pal.input_border
        };

        let any_open = OPEN_SELECT.with(|slot| slot.borrow().is_some());
        let (_, trigger) = ui
            .container(
                Style::row()
                    .w(box_w)
                    .h(SELECT_BOX_HEIGHT)
                    .px(8.0)
                    .gap(4.0)
                    .rounded(SELECT_BOX_RADIUS)
                    .bg(box_bg)
                    .border(STROKE_THICKNESS, box_border)
                    .items_center()
                    .justify_between(),
            )
            .hover(|s| {
                if any_open {
                    s
                } else {
                    s.border(STROKE_THICKNESS, pal.focus_border)
                }
            })
            .children_with_response(|ui| {
                ui.text(current_label)
                    .text_size(13)
                    .truncate()
                    .text_color(pal.input_fg);
                let codicon_font = active_codicon_font();
                if let Some(ch) = codicon_glyph("chevron-down")
                    && codicon_font != FontKind::Ui
                {
                    ui.text(ch)
                        .font(codicon_font)
                        .text_size(12.0)
                        .text_color(pal.muted_fg);
                } else {
                    ui.text("v").text_size(11.0).text_color(pal.muted_fg);
                }
            });
        if trigger.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }

        let key = trigger.id();
        let mut is_open = false;
        let mut focused_idx = *selected;
        let mut opened_now = false;

        if trigger.clicked() {
            OPEN_SELECT.with(|slot| {
                let mut guard = slot.borrow_mut();
                if guard.is_some_and(|(id, _)| id == key) {
                    *guard = None;
                } else {
                    *guard = Some((key, (*selected).min(options.len().saturating_sub(1))));
                    opened_now = true;
                }
            });
            ui.request_repaint();
        }

        OPEN_SELECT.with(|slot| {
            if let Some((id, f_idx)) = *slot.borrow()
                && id == key
            {
                is_open = true;
                focused_idx = f_idx.min(options.len().saturating_sub(1));
            }
        });

        if !is_open {
            return false;
        }

        if ui.take_key(Key::Escape) {
            OPEN_SELECT.with(|s| *s.borrow_mut() = None);
            ui.request_repaint();
            return false;
        }
        if ui.take_key(Key::Down) && !options.is_empty() {
            focused_idx = (focused_idx + 1).min(options.len() - 1);
            OPEN_SELECT.with(|s| *s.borrow_mut() = Some((key, focused_idx)));
            ui.request_repaint();
        }
        if ui.take_key(Key::Up) {
            focused_idx = focused_idx.saturating_sub(1);
            OPEN_SELECT.with(|s| *s.borrow_mut() = Some((key, focused_idx)));
            ui.request_repaint();
        }

        let tr = trigger.rect();
        let drop_x = tr.x;
        let drop_y = tr.y + tr.h;
        let drop_bg = if pal.is_dark {
            if pal.modern_ui {
                Color::hex(0x191A1B)
            } else {
                Color::hex(0x1F1F1F)
            }
        } else {
            pal.menu_bg
        };
        let sel_bg = if pal.is_dark {
            if pal.modern_ui {
                Color::hex(0x297AA0)
            } else {
                Color::hex(0x04395E)
            }
        } else {
            Color::hex(0x0069CC)
        };
        let sel_fg = Color::hex(0xFFFFFF);
        let desc_fg = pal.fg.alpha(0.88);
        let row_radius = if pal.modern_ui { 4.0 } else { 0.0 };
        let outer_radius = if pal.modern_ui { 4.0 } else { 2.0 };

        let mut picked: Option<usize> = None;
        let mut clicked_inside = false;

        ui.overlay(Place::At(drop_x, drop_y))
            .w(box_w)
            .bg(drop_bg)
            .border(STROKE_THICKNESS, box_border)
            .rounded(outer_radius)
            .children(|ui| {
                ui.column().w_fill().children(|ui| {
                    for (idx, &(_, label)) in options.iter().enumerate() {
                        let is_focused = idx == focused_idx;
                        let is_default = meta.default_index == Some(idx);
                        let (_, row_r) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(22.0)
                                    .pl(8.0)
                                    .pr(10.0)
                                    .rounded(row_radius)
                                    .bg(if is_focused {
                                        sel_bg
                                    } else {
                                        Color::hex(0x000000).alpha(0.0)
                                    })
                                    .items_center()
                                    .justify_between(),
                            )
                            .hover(|s| {
                                if is_focused {
                                    s
                                } else {
                                    s.bg(pal.hover_bg)
                                }
                            })
                            .children_with_response(|ui| {
                                {
                                    let lbl = ui
                                        .text(label)
                                        .text_size(13)
                                        .truncate()
                                        .text_color(if is_focused { sel_fg } else { pal.fg });
                                    if is_focused {
                                        lbl.font_semibold();
                                    }
                                }
                                if is_default {
                                    ui.text("default").text_size(12).text_color(if is_focused {
                                        sel_fg.alpha(0.85)
                                    } else {
                                        pal.muted_fg
                                    });
                                }
                            });
                        if row_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if row_r.clicked() {
                            picked = Some(idx);
                            clicked_inside = true;
                        }
                    }

                    if let Some(desc) = meta.description {
                        ui.container(Style::row().w_fill().h(1.0).bg(box_border))
                            .children(|_| {});
                        ui.container(Style::column().w_fill().px(6.0).py(7.0))
                            .children(|ui| {
                                ui.text(desc).text_size(12).text_color(desc_fg);
                            });
                    }
                });
            });

        if ui.take_key(Key::Enter) {
            picked = Some(focused_idx);
        }

        if let Some(new_idx) = picked {
            OPEN_SELECT.with(|s| *s.borrow_mut() = None);
            ui.request_repaint();
            if new_idx < options.len() && new_idx != *selected {
                *selected = new_idx;
                return true;
            }
            return false;
        }

        if !opened_now && ui.input().pressed && !clicked_inside && !trigger.hovered() {
            OPEN_SELECT.with(|s| *s.borrow_mut() = None);
            ui.request_repaint();
        }

        false
    }
}
