use cpui::{Color, CursorIcon, Place, Style, Ui};

use super::super::record::RecordKeysState;
use super::DEFINE_KEYBINDING_PROMPT;
use crate::vsc_ui::VscPalette;

/// `.keybindings-editor { padding: 11px 0 0 27px }` (`keybindingsEditor.css:7`).
const KEYBINDINGS_EDITOR_PAD_LEFT: f32 = 27.0;
const KEYBINDINGS_EDITOR_PAD_TOP: f32 = 11.0;
/// `modalEditorPart.ts` `MODAL_BORDER_WIDTH`.
const MODAL_BORDER: f32 = 1.0;
/// `DefineKeybindingWidget.WIDTH` / `.HEIGHT` (`keybindingWidgets.ts:137-138`).
const DEFINE_WIDGET_WIDTH: f32 = 400.0;
const DEFINE_WIDGET_HEIGHT: f32 = 110.0;

/// Places `.defineKeybindingWidget` with the live Electron layout math.
///
/// `KeybindingsEditor.layout` sizes the overlay to the modal editor part
/// (`modalWidth - 2`, `modalHeight - 2 - 33`). The overlay is `position:absolute`
/// with `left/top:auto`, so its static origin is the editor padding box
/// (`+27`, `+11`). `layout()` then sets
/// `left = round((layout.width - 400) / 2)` and
/// `top = round((layout.height - 110) / 2)` on the `400×110` content box
/// (`+20px` pad `+2px` border → `422×132`).
fn define_keybinding_card_origin(
    win_w: f32,
    win_h: f32,
    modal_host: Option<bool>,
    card_w: f32,
    card_h: f32,
) -> (f32, f32) {
    if let Some(modal_maximized) = modal_host {
        let modal = crate::preferences_modal::preferences_modal_rect(win_w, win_h, modal_maximized);
        let layout_w = (modal.w - MODAL_BORDER * 2.0).max(DEFINE_WIDGET_WIDTH);
        let layout_h =
            (modal.h - MODAL_BORDER * 2.0 - crate::preferences_modal::PREFERENCES_MODAL_HEADER_H)
                .max(DEFINE_WIDGET_HEIGHT);
        let widget_left = ((layout_w - DEFINE_WIDGET_WIDTH) * 0.5).round();
        let widget_top = ((layout_h - DEFINE_WIDGET_HEIGHT) * 0.5).round();
        let card_x = modal.x + MODAL_BORDER + KEYBINDINGS_EDITOR_PAD_LEFT + widget_left;
        let card_y = modal.y
            + MODAL_BORDER
            + crate::preferences_modal::PREFERENCES_MODAL_HEADER_H
            + KEYBINDINGS_EDITOR_PAD_TOP
            + widget_top;
        (card_x, card_y)
    } else {
        (
            ((win_w - card_w) * 0.5).max(8.0),
            ((win_h - card_h) * 0.5 + 39.0).max(8.0),
        )
    }
}

/// Renders the centered translucent-backdrop `.defineKeybindingWidget` modal card.
/// Returns `(dismiss_requested, optional_conflict_filter_query, card_rect)`.
pub(super) fn render_define_keybinding_modal(
    ui: &mut Ui<'_>,
    rec: &RecordKeysState,
    pal: &VscPalette,
    fg: Color,
    muted: Color,
    warn_fg: Color,
    modal_host: Option<bool>,
) -> (bool, Option<String>, cpui::Rect) {
    let (win_w, win_h) = ui.window_size();
    // Exact upstream `DefineKeybindingWidget` (`keybindingWidgets.ts:138`, `keybindings.css:7`):
    // `WIDTH=400 + 20px pad + 2px border = 422`, `HEIGHT=110 + 20px pad + 2px border = 132`.
    let card_w = 422.0_f32.min((win_w - 32.0).max(260.0));
    let conflict_lines = rec.conflicts.len().min(3) as f32;
    let card_h = if rec.conflicts.is_empty() {
        132.0
    } else {
        152.0 + conflict_lines * 18.0
    };
    let (card_x, card_y) = define_keybinding_card_origin(win_w, win_h, modal_host, card_w, card_h);
    let backdrop = crate::transparent();

    let mut filter_query: Option<String> = None;

    let (_, backdrop_resp) = ui.key("define-kb-backdrop", |ui| {
        ui.overlay(Place::At(0.0, 0.0))
            .size(win_w, win_h)
            .bg(backdrop)
            .children_with_response(|_| {})
    });

    let (_, card_resp) = ui.key("define-kb-card", |ui| {
        ui.overlay(Place::At(card_x, card_y))
            .size(card_w, card_h)
            .bg(pal.editor_widget_bg)
            .border(1, pal.editor_widget_border)
            .rounded(crate::vsc_ui::CORNER_RADIUS_LARGE)
            .shadow(12, 0, pal.widget_shadow.alpha(0.14))
            .px(11)
            .pt(11)
            .pb(10)
            .gap(10)
            .children_with_response(|ui| {
                // Prompt matching VS Code `.defineKeybindingWidget .message`.
                ui.container(Style::row().w_fill().center()).children(|ui| {
                    ui.text(DEFINE_KEYBINDING_PROMPT)
                        .text_size(13)
                        .line_height(18)
                        .text_color(fg);
                });

                // Live split keycap input preview box (blank at rest per live Electron `fw_40`).
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(30)
                        .px(8)
                        .rounded(4)
                        .bg(pal.input_bg)
                        .border(1, pal.focus_border)
                        .center(),
                )
                .children(|ui| {
                    if !rec.captured_display.is_empty() {
                        crate::vsc_ui::VscKeybindingLabel::show(ui, &rec.captured_display);
                    }
                });

                // Show command/hint line only while actively recording or resolving conflicts.
                if !rec.captured_display.is_empty() || !rec.conflicts.is_empty() {
                    ui.container(Style::row().w_fill().justify_between().items_center())
                        .children(|ui| {
                            ui.text(&rec.command_label)
                                .text_size(11)
                                .text_color(muted)
                                .truncate();
                            ui.text("Enter to save · Esc to cancel")
                                .text_size(10)
                                .text_color(muted);
                        });
                }

                if !rec.conflicts.is_empty() {
                    let link_label = format_args!(
                        "{} existing command(s) have this keybinding",
                        rec.conflicts.len()
                    );
                    let (_, link_r) = ui
                        .container(Style::row().w_fill().items_center())
                        .children_with_response(|ui| {
                            ui.text(link_label).text_size(11).text_color(warn_fg);
                        });
                    if link_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if link_r.clicked()
                        && let Some(chord) = rec.current_chord()
                    {
                        filter_query = Some(format!("\"{}\"", chord.to_jsonc_spec()));
                    }
                    for conflict in rec.conflicts.iter().take(3) {
                        ui.container(
                            Style::row()
                                .w_fill()
                                .gap(8)
                                .items_center()
                                .overflow_hidden(),
                        )
                        .children(|ui| {
                            ui.text(&conflict.label)
                                .text_size(11)
                                .text_color(fg)
                                .truncate();
                            ui.text(&conflict.when_label)
                                .text_size(10)
                                .text_color(warn_fg)
                                .truncate();
                            ui.text(conflict.source.label())
                                .text_size(10)
                                .text_color(muted);
                        });
                    }
                }
            })
    });
    let measured = card_resp.rect();
    let card_rect = if measured.w > 0.0 && measured.h > 0.0 {
        measured
    } else {
        cpui::Rect::new(card_x, card_y, card_w, card_h)
    };

    let clicked_outside = backdrop_resp.clicked()
        && ui
            .input()
            .pointer
            .is_none_or(|(px, py)| !card_rect.contains(px, py));
    (clicked_outside, filter_query, card_rect)
}
