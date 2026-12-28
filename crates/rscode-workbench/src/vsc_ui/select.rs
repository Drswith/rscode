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

use cpui::{CursorIcon, FontKind, Key, Place, Style, Ui};

use super::{
    SELECT_BOX_HEIGHT, SELECT_BOX_RADIUS, STROKE_THICKNESS, VscPalette, active_codicon_font,
    codicon_glyph,
};

thread_local! {
    static OPEN_SELECT: RefCell<Option<(cpui::Id, usize)>> = const { RefCell::new(None) };
}

/// Resets any open `VscSelect` dropdown state (used by deterministic tests).
pub fn reset_select_dropdown_state() {
    dismiss_dropdown();
}

pub(crate) fn dropdown_open() -> bool {
    OPEN_SELECT.with_borrow(Option::is_some)
}

pub(crate) fn dismiss_dropdown() -> bool {
    OPEN_SELECT.with(|s| s.borrow_mut().take().is_some())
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
        // settingsEditor2.css:698–703 inherits the workbench system font.
        let font = super::system_font::system_font();
        let box_w = width.max(100.0);
        let current_label = options.get(*selected).map_or("", |&(_, label)| label);
        let box_bg = pal.settings_dropdown_bg;
        let box_border = pal.settings_dropdown_border;
        let any_open = dropdown_open();
        let (_, trigger) = ui
            .container(
                Style::row()
                    .w(box_w)
                    .h(SELECT_BOX_HEIGHT)
                    // settingsEditor2.css .setting-item-contents .monaco-select-box
                    .pl(6.0 + STROKE_THICKNESS)
                    .py(2.0 + STROKE_THICKNESS)
                    .pr(4.0)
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
                // CSS centers the ascent/descent box. cpui centers capital height instead.
                let m = ui.font_system().metrics(font);
                let offset = if m.cap_height > 0.0 {
                    m.ascent.round() - m.descent.round() - m.cap_height
                } else {
                    0.0
                };
                ui.text(current_label).mt(offset)
                    .font(font.kind).letter_spacing(font.letter_spacing).text_size(font.size)
                    .line_height(font.size * 1.4)
                    .truncate()
                    .text_color(pal.settings_dropdown_fg);
                let codicon_font = active_codicon_font();
                if let Some(ch) = codicon_glyph("chevron-down")
                    && codicon_font != FontKind::Ui
                {
                    // style.css:262–274 centers the 16px glyph in a 16px line box.
                    ui.text(ch)
                        .font(codicon_font)
                        .text_size(16.0).line_height(16.0)
                        .text_color(pal.settings_dropdown_fg);
                } else {
                    ui.text("v").text_size(11.0).text_color(pal.settings_dropdown_fg);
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
            ui.focus(&trigger);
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
        let drop_y = (tr.y + tr.h).round();
        let drop_bg = pal.settings_dropdown_list_bg;
        // selectBoxCustom.ts:428-437 uses selectListBorder only for a borderless trigger.
        let has_border = box_border != box_bg;
        let divider = if has_border { box_border } else { pal.settings_dropdown_list_border };
        let sel_bg = pal.list_focus_bg;
        let sel_fg = pal.list_focus_fg;
        let row_radius = if pal.modern_ui { super::CORNER_RADIUS_SMALL } else { 0.0 };
        let mut picked: Option<usize> = None;
        let (_, dropdown) = ui.overlay(Place::At(drop_x, drop_y))
            .w(box_w)
            .bg(drop_bg)
            .border(STROKE_THICKNESS, if has_border { box_border } else { crate::transparent() })
            .rounded(if pal.modern_ui { super::CORNER_RADIUS_SMALL } else { super::CORNER_RADIUS_LARGE })
            // selectBoxCustom.css:10 / style.css:70. CSS blur sigma is radius / 2.
            // cpui's smoothstep falloff has variance spread² / 5.
            .shadow(12.0 * 5.0_f32.sqrt() / 2.0, 0.0, pal.widget_shadow.alpha(0.14))
            .p(STROKE_THICKNESS)
            .children_with_response(|ui| {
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
                                        crate::transparent()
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
                                // selectBoxCustom.ts changes focus colors without changing weight.
                                ui.text(label).font(font.kind).letter_spacing(font.letter_spacing).text_size(font.size)
                                    .text_color(if is_focused { sel_fg } else { pal.settings_dropdown_fg });
                                if is_default {
                                    ui.text("default").font(font.kind).letter_spacing(font.letter_spacing).text_size(font.size).text_color(if is_focused {
                                        sel_fg
                                    } else {
                                        pal.picker_group_fg
                                    });
                                }
                            });
                        if row_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if row_r.clicked() {
                            picked = Some(idx);
                        }
                    }

                    if let Some(desc) = meta.description {
                        ui.container(Style::row().w_fill().h(1.0).bg(divider))
                            .children(|_| {});
                        ui.container(Style::column().w_fill().px(6.0).py(5.0))
                            .children(|ui| {
                                // selectBoxCustom.ts:476 sets only the background. Inherit workbench foreground.
                                ui.text(desc).font(font.kind).letter_spacing(font.letter_spacing).text_size(font.size)
                                    .line_height(13.0 * 1.4).text_color(pal.description_fg);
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

        if !opened_now && ui.input().pressed && !trigger.hovered()
            && !ui.pointer().is_some_and(|(x, y)| dropdown.rect().contains(x, y))
        {
            OPEN_SELECT.with(|s| *s.borrow_mut() = None);
            ui.request_repaint();
        }

        false
    }
}
