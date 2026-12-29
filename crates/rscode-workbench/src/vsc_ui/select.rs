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

use crate::focus_zone::{list_index, pointer_action, take_list_key};
use std::cell::Cell;

use cpui::{CursorIcon, FontKind, Key, Place, Style, Ui};

use super::{
    SELECT_BOX_HEIGHT, SELECT_BOX_RADIUS, STROKE_THICKNESS, VscPalette, active_codicon_font,
    codicon_glyph,
};

#[derive(Clone, Copy)]
struct Dropdown {
    id: cpui::Id,
    index: usize,
    pointer: Option<(f32, f32)>,
    key: Option<Key>,
    seen: bool,
}

thread_local! {
    static OPEN_SELECT: Cell<Option<Dropdown>> = const { Cell::new(None) };
}

/// Resets any open `VscSelect` dropdown state (used by deterministic tests).
pub fn reset_select_dropdown_state() {
    dismiss_dropdown();
}

pub(crate) fn dropdown_open() -> bool {
    OPEN_SELECT.get().is_some()
}

pub(crate) fn dismiss_dropdown() -> bool {
    OPEN_SELECT.take().is_some()
}

fn select_key(ui: &mut Ui<'_>) -> Option<Key> {
    take_list_key(ui, true).or_else(|| ui.take_key(Key::Tab).then_some(Key::Tab))
}

pub(crate) fn begin_frame(ui: &mut Ui<'_>) {
    let mut open = ui.local("open-select", || None::<Dropdown>);
    if !ui.window_focused() {
        open = None;
    } else if let Some(dropdown) = &mut open {
        dropdown.seen = false;
        dropdown.key = select_key(ui);
    }
    OPEN_SELECT.set(open);
}

pub(crate) fn finish_frame(ui: &mut Ui<'_>) {
    let open = OPEN_SELECT.get().filter(|s| s.seen);
    OPEN_SELECT.set(open);
    ui.local_mut("open-select", || None, |slot| *slot = open);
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
        let open_keys: &[Key] = if crate::menus::MenuWhenEnv::for_context_menu().is_macos {
            &[Key::Space, Key::Enter, Key::Up, Key::Down]
        } else {
            &[Key::Space, Key::Enter]
        };
        let (control, trigger) = ui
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
            .focus_within(|s| if any_open { s } else { s.border(STROKE_THICKNESS, pal.focus_border) })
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
                ui.text(current_label)
                    .mt(offset)
                    .font(font.kind)
                    .letter_spacing(font.letter_spacing)
                    .text_size(font.size)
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
                        .text_size(16.0)
                        .line_height(16.0)
                        .text_color(pal.settings_dropdown_fg);
                } else {
                    ui.text("v")
                        .text_size(11.0)
                        .text_color(pal.settings_dropdown_fg);
                }
                // A cpui container cannot take focus. Keep the visual labels in the layout.
                ui.container(Style::row().absolute().inset(0))
                    .children(|ui| {
                        ui.canvas(box_w, SELECT_BOX_HEIGHT)
                            .keys(open_keys)
                            .aria_role(cpui::accesskit::Role::ComboBox)
                            .aria_label(current_label)
                            .paint(|_| {})
                    })
            });
        if trigger.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }

        let key = trigger.id();
        let mut opened_now = false;
        let keyboard = !any_open
            && open_keys
                .iter()
                .any(|&k| ui.key_pressed_on(&control, k) && ui.take_key(k));
        if (trigger.clicked() || control.clicked() || keyboard) && ui.window_focused() {
            ui.focus(&control);
            ui.request_repaint();
            if OPEN_SELECT.get().is_some_and(|s| s.id == key) {
                dismiss_dropdown();
                return false;
            }
            OPEN_SELECT.set(Some(Dropdown {
                id: key,
                index: *selected,
                pointer: ui.pointer(),
                key: None,
                seen: true,
            }));
            opened_now = true;
        }
        let Some(mut open) = OPEN_SELECT.get().filter(|s| s.id == key) else {
            return false;
        };
        let nav = open.key.take().or_else(|| select_key(ui));
        if !ui.window_focused() || options.is_empty() || nav == Some(Key::Escape) {
            dismiss_dropdown();
            if nav == Some(Key::Escape) {
                ui.focus(&control);
            }
            ui.request_repaint();
            return false;
        }
        let pointer_nav = !opened_now && nav.is_none() && pointer_action(ui, open.pointer);
        open.pointer = ui.pointer();
        open.seen = true;
        open.index = open.index.min(options.len() - 1);

        let tr = trigger.rect();
        let (win_w, win_h) = ui.window_size();
        let box_w = box_w.min(win_w);
        let drop_x = tr.x.clamp(0., win_w - box_w);
        let footer_key = ("select-footer", key, box_w.to_bits());
        let footer = if meta.description.is_some() {
            ui.local(footer_key, || 11. + 13. * 1.4)
        } else {
            0.
        };
        let Some((drop_y, list_height)) = list_layout(tr, win_h, options.len(), footer) else {
            dismiss_dropdown();
            return false;
        };
        let reveal = opened_now || nav.is_some();
        if let Some(k) = nav {
            let page = (list_height / OPTION_HEIGHT).floor().max(1.) as usize;
            open.index = list_index(k, open.index, options.len(), page, false);
        }
        let focused_idx = open.index;
        let height = list_height + footer + 2. * STROKE_THICKNESS;
        let drop_bg = pal.settings_dropdown_list_bg;
        // selectBoxCustom.ts:428-437 uses selectListBorder only for a borderless trigger.
        let has_border = box_border != box_bg;
        let divider = if has_border {
            box_border
        } else {
            pal.settings_dropdown_list_border
        };
        let sel_bg = pal.list_focus_bg;
        let sel_fg = pal.list_focus_fg;
        let row_radius = if pal.modern_ui {
            super::CORNER_RADIUS_SMALL
        } else {
            0.0
        };
        let mut picked: Option<usize> = None;
        let radius = if pal.modern_ui {
            super::CORNER_RADIUS_SMALL
        } else {
            super::CORNER_RADIUS_LARGE
        };
        let mut measured = 0.;
        ui.overlay(Place::At(drop_x, drop_y))
            .w(box_w)
            .children(|ui| {
                if height > 0.0 && height <= win_h && box_w <= win_w {
                    let color = pal.widget_shadow.alpha(0.14);
                    let size = (box_w.round() as usize, height.round() as usize);
                    let cache = (
                        "select-shadow",
                        size,
                        radius.to_bits(),
                        [color.r, color.g, color.b].map(f32::to_bits),
                    );
                    if let Some(shadow) = ui.local(cache, || dropdown_shadow(size, radius, color)) {
                        let pad = SHADOW_PAD as f32;
                        ui.container(Style::row().absolute().left(-pad).top(-pad))
                            .children(|ui| {
                                ui.image(&shadow).size(box_w + 2. * pad, height + 2. * pad);
                            });
                    }
                }
                ui.container(
                    Style::column()
                        .w_fill()
                        .bg(drop_bg)
                        .border(
                            STROKE_THICKNESS,
                            if has_border {
                                box_border
                            } else {
                                crate::transparent()
                            },
                        )
                        .rounded(radius)
                        .p(STROKE_THICKNESS),
                )
                .children(|ui| {
                    let mut rows = |ui: &mut Ui<'_>| {
                        for (idx, &(_, label)) in options.iter().enumerate() {
                            let is_focused = idx == focused_idx;
                            let is_default = meta.default_index == Some(idx);
                            let (_, row_r) = ui
                                .container(
                                    Style::row()
                                        .w_fill()
                                        .h(OPTION_HEIGHT)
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
                                .children_with_response(|ui| {
                                    // selectBoxCustom.ts changes focus colors without changing weight.
                                    ui.text(label)
                                        .font(font.kind)
                                        .letter_spacing(font.letter_spacing)
                                        .text_size(font.size)
                                        .text_color(if is_focused {
                                            sel_fg
                                        } else {
                                            pal.settings_dropdown_fg
                                        });
                                    if is_default {
                                        ui.text("default")
                                            .font(font.kind)
                                            .letter_spacing(font.letter_spacing)
                                            .text_size(font.size)
                                            .text_color(if is_focused {
                                                sel_fg
                                            } else {
                                                pal.picker_group_fg
                                            });
                                    }
                                });
                            if reveal && is_focused {
                                ui.scroll_into_view(&row_r);
                            }
                            if row_r.hovered() {
                                if pointer_nav {
                                    open.index = idx;
                                }
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if row_r.clicked() {
                                picked = Some(idx);
                            }
                        }
                    };
                    if list_height < options.len() as f32 * OPTION_HEIGHT {
                        super::VscScrollArea::new()
                            .w_fill()
                            .h(list_height)
                            .children(ui, rows);
                    } else {
                        rows(ui);
                    }
                    if let Some(desc) = meta.description {
                        ui.container(Style::row().w_fill().h(1.0).bg(divider))
                            .children(|_| {});
                        let (_, description) = ui
                            .container(Style::column().w_fill().px(6.0).py(5.0))
                            .children_with_response(|ui| {
                                // selectBoxCustom.ts:476 sets only the background. Inherit workbench foreground.
                                ui.text(desc)
                                    .font(font.kind)
                                    .letter_spacing(font.letter_spacing)
                                    .text_size(font.size)
                                    .line_height(13.0 * 1.4)
                                    .text_color(pal.description_fg);
                            });
                        measured = description.rect().h;
                    }
                });
            });
        if measured > 0. && measured + 1. != footer {
            ui.local_mut(footer_key, || 0., |h| *h = measured + 1.);
            ui.request_repaint();
        }

        if focused_idx != open.index {
            ui.request_repaint();
        }
        OPEN_SELECT.set(Some(open));
        if matches!(nav, Some(Key::Enter | Key::Tab)) {
            picked = Some(focused_idx);
        }

        if let Some(new_idx) = picked {
            ui.focus(&control);
            dismiss_dropdown();
            ui.request_repaint();
            if new_idx < options.len() && new_idx != *selected {
                *selected = new_idx;
                return true;
            }
            return false;
        }

        if !opened_now
            && (ui.input().pressed || ui.input().secondary)
            && !trigger.hovered()
            && !ui
                .pointer()
                .is_some_and(|(x, y)| cpui::Rect::new(drop_x, drop_y, box_w, height).contains(x, y))
        {
            dismiss_dropdown();
            ui.request_repaint();
        }

        false
    }
}

// selectBoxCustom.css:6–11, style.css:70. A 12px CSS blur has sigma 6px.
// Integrate the Gaussian over the rounded border box, including its corners.
const SIGMA: f32 = 12.0 / 2.0;
const SHADOW_PAD: usize = (3.0 * SIGMA) as usize;

fn dropdown_shadow(
    (w, h): (usize, usize),
    radius: f32,
    color: cpui::Color,
) -> Option<cpui::Bitmap> {
    let pad = SHADOW_PAD;
    let (width, height) = (w + 2 * pad, h + 2 * pad);
    let mut cdf = [0.; 2 * SHADOW_PAD + 2];
    for i in 0..=2 * pad {
        cdf[i + 1] = cdf[i] + (-0.5 * ((i as f32 - pad as f32) / SIGMA).powi(2)).exp();
    }
    let total = cdf[2 * pad + 1];
    let span = |x: usize, lo: usize, hi: usize| {
        let sample = |edge| cdf[(x + 1).saturating_sub(edge).min(2 * pad + 1)];
        (sample(lo) - sample(hi)) / total
    };
    let r = (radius as usize).min(w / 2).min(h / 2);
    let rgb = [color.r, color.g, color.b].map(|v| (v * 255.).round() as u8);
    let mut pixels = vec![0; width * height * 4];
    for y in 0..height.div_ceil(2) {
        let strip = span(y, r, h - r);
        for x in 0..width.div_ceil(2) {
            let mut coverage = strip * span(x, 0, w);
            if y < 2 * pad + r {
                for i in 0..r {
                    let dy = (r - i) as f32 - 0.5;
                    let inset = r - ((r * r) as f32 - dy * dy).sqrt().round() as usize;
                    let weight = span(y, i, i + 1) + span(y, h - i - 1, h - i);
                    coverage += weight * span(x, inset, w - inset);
                }
            }
            let alpha = (color.a * coverage * 255.).round() as u8;
            for row in [y, height - 1 - y] {
                for col in [x, width - 1 - x] {
                    let ix = (row * width + col) * 4;
                    pixels[ix..ix + 3].copy_from_slice(&rgb);
                    pixels[ix + 3] = alpha;
                }
            }
        }
    }
    cpui::Bitmap::from_rgba(width as u32, height as u32, pixels)
}

#[test]
fn dropdown_shadow_has_a_symmetric_falloff() {
    let color = VscPalette::current().widget_shadow.alpha(0.14);
    let shadow = dropdown_shadow((80, 60), 4., color).unwrap();
    let (w, h) = shadow.size();
    let row = (h / 2 * w) as usize;
    let alpha = |x| shadow.rgba()[(row + x) * 4 + 3];
    for x in 1..SHADOW_PAD {
        assert!(alpha(x - 1) <= alpha(x));
        assert_eq!(alpha(x), alpha(w as usize - x - 1));
    }
    assert!(alpha(SHADOW_PAD) > alpha(0));
}

const OPTION_HEIGHT: f32 = 22.;

// selectBoxCustom.ts:622–727 flips only when fewer than three complete options fit.
fn list_layout(tr: cpui::Rect, window: f32, count: usize, footer: f32) -> Option<(f32, f32)> {
    let chrome = footer + 2. * STROKE_THICKNESS;
    let capacity = |space: f32| ((space - chrome) / OPTION_HEIGHT).floor() as usize;
    let above = capacity(tr.y - 2.);
    let below = capacity(window - tr.bottom());
    let flip = below < 3 && above > below && count > below;
    let visible = count.min(if flip { above } else { below });
    if tr.y < 2. || tr.bottom() > window || visible == 0 {
        return None;
    }
    let height = visible as f32 * OPTION_HEIGHT;
    let y = if flip {
        tr.y - chrome - height
    } else {
        tr.bottom()
    };
    Some((y.round(), height))
}

#[test]
fn select_keeps_complete_options_and_reserves_description() {
    let trigger = cpui::Rect::new(0., 152., 120., 26.);
    assert_eq!(list_layout(trigger, 224., 10, 0.), Some((18., 132.)));
    assert_eq!(list_layout(trigger, 224., 2, 0.), Some((178., 44.)));
    assert_eq!(list_layout(trigger, 280., 10, 30.), Some((178., 66.)));
    assert_eq!(list_layout(trigger, 174., 10, 0.), None);
}
