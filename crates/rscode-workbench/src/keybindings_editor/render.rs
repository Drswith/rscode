//! Pure-CPU virtualized table renderer, `@source:` / key-lookup search bar with inline filter
//! icons, centered translucent-backdrop `Define Keybinding` modal recorder, zebra striping, hover
//! pencil edit icon, and row context menu for the Keyboard Shortcuts Editor (`DRS-321`, `DRS-351`).

use std::cell::Cell;

use cpui::{Color, CursorIcon, Key, Place, Side, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::CommandRegistry;

use super::record::{RecordKeyOutcome, RecordKeysState, cpui_shortcut_to_key_stroke};
use super::{KeybindingRow, KeybindingsEditorAction, KeybindingsEditorState};
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::VscPalette;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

/// Fixed row height used for virtualized scrolling (`24px` matching live Electron `1.151.1`).
pub const ROW_HEIGHT: f32 = 24.0;

/// Exact prompt shown inside the centered `.defineKeybindingWidget` modal recorder.
pub const DEFINE_KEYBINDING_PROMPT: &str =
    "Press desired key combination and then press ENTER.";

thread_local! {
    static KB_HOVERED_ROW: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Resets row hover state (useful in deterministic tests).
#[allow(dead_code)]
pub(crate) fn reset_keybindings_hover() {
    KB_HOVERED_ROW.with(|c| c.set(None));
}

/// Renders the `TabKind::KeybindingsEditor` view inside an editor group.
#[allow(clippy::too_many_arguments)]
pub fn render_keybindings_editor(
    ui: &mut Ui<'_>,
    state: &mut KeybindingsEditorState,
    keymap: &rscode_workspace::KeychordMachine,
    registry: &CommandRegistry,
    theme: &ThemePackage,
    nls: &rscode_workspace::nls::NlsCatalog,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> KeybindingsEditorAction {
    let mut action = KeybindingsEditorAction::None;
    let c = &theme.colors;
    let bg = to_cpui_color(c.editor_bg);
    let fg = to_cpui_color(c.foreground);
    let muted = to_cpui_color(c.tab_inactive_fg);
    let border = to_cpui_color(c.tab_border);
    let list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);
    let active_bg = list_colors.active_selection_bg;
    let hover_bg = to_cpui_color(c.list_hover_bg);
    let warn_fg = to_cpui_color(c.editor_warning_fg);
    let err_fg = to_cpui_color(c.editor_error_fg);
    let ok_fg = to_cpui_color(c.tab_active_border_top);
    let pal = VscPalette::current();
    let when_ctx = rscode_workspace::WhenContext::empty();
    let prev_hovered_row = KB_HOVERED_ROW.with(Cell::get);
    let mut next_hovered_row: Option<usize> = None;

    // Handle active centered `Define Keybinding` modal input first so shortcuts are captured
    // before table navigation or inline search recording.
    if let Some(mut rec) = state.recording.take() {
        match rec.poll_ui_input(ui, keymap, registry, keymap.platform()) {
            RecordKeyOutcome::Canceled => {}
            RecordKeyOutcome::Commit {
                command,
                previous_chord,
                chord,
                when,
            } => {
                action = KeybindingsEditorAction::CommitBinding {
                    command,
                    previous_chord,
                    new_chord: chord,
                    when,
                };
            }
            RecordKeyOutcome::Pending => {
                state.recording = Some(rec);
            }
        }
    } else if state.record_filter_active {
        // Inline search-bar `Record Keys` mode writes quoted chord lookup into `state.query`.
        if ui.take_key(Key::Escape) {
            state.record_filter_active = false;
        } else if let Some(&shortcut) = ui.input().shortcuts.first()
            && let Some(stroke) = cpui_shortcut_to_key_stroke(shortcut)
        {
            state.query = format!("\"{}\"", stroke.to_jsonc_spec());
            state.record_filter_active = false;
            state.mark_dirty();
        }
    }

    // Handle inline `Change When Expression` input cancel on Escape.
    if state.editing_when.is_some() && ui.key_pressed(Key::Escape) {
        state.editing_when = None;
    }

    ui.container(Style::column().fill().bg(bg).overflow_hidden())
        .children(|ui| {
            // Top search bar with inline `Record Keys`, `Clear`, and `Sort by Precedence` icons.
            // (`keybindingsEditor.css`: padding 11px 10px 11px 27px).
            ui.container(
                Style::column()
                    .w_fill()
                    .pl(27)
                    .pr(10)
                    .pt(11)
                    .pb(11)
                    .gap(6)
                    .bg(bg),
            )
            .children(|ui| {
                let focus_search = state.focus_search_pending;
                state.focus_search_pending = false;
                let placeholder = if state.record_filter_active {
                    nls.lookup_plain(crate::nls::keys::KB_RECORD_PLACEHOLDER)
                } else if nls.is_empty() {
                    "Type to search in keybindings (e.g. @source:user or \"cmd+k\")"
                } else {
                    nls.lookup_plain(crate::nls::keys::KB_SEARCH_PLACEHOLDER)
                };
                let mut toggle_record_filter = false;
                let mut clear_clicked = false;
                let mut toggle_sort_precedence = false;
                let has_query = !state.query.is_empty();
                let record_active = state.record_filter_active;
                let sort_active = state.sort_by_precedence;

                let resp = crate::vsc_ui::VscTextInput::show_with_trailing_sized(
                    ui,
                    &mut state.query,
                    placeholder,
                    0.0,
                    30.0,
                    focus_search,
                    |ui, p| {
                        // Record Keys icon.
                        let (_, rec_r) = ui
                            .container(
                                Style::row()
                                    .size(20, 20)
                                    .rounded(3)
                                    .bg(if record_active {
                                        p.input_opt_active_bg
                                    } else {
                                        transparent()
                                    })
                                    .border(
                                        1,
                                        if record_active {
                                            p.input_opt_active_border
                                        } else {
                                            transparent()
                                        },
                                    )
                                    .center(),
                            )
                            .hover(|s| {
                                if record_active {
                                    s
                                } else {
                                    s.bg(p.input_opt_hover_bg)
                                }
                            })
                            .children_with_response(|ui| {
                                render_codicon(
                                    ui,
                                    icons,
                                    font_kinds,
                                    "record-keys",
                                    "⌨",
                                    13.0,
                                    if record_active {
                                        p.input_opt_active_fg
                                    } else {
                                        muted
                                    },
                                );
                            });
                        if rec_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        workbench_tooltip(
                            ui,
                            &rec_r,
                            "Record Keys",
                            None,
                            Side::Bottom,
                            keymap,
                            when_ctx,
                        );
                        if rec_r.clicked() {
                            toggle_record_filter = true;
                        }

                        // Clear Keybindings Search Input icon.
                        let (_, clr_r) = ui
                            .container(Style::row().size(20, 20).rounded(3).center())
                            .hover(|s| {
                                if has_query {
                                    s.bg(p.input_opt_hover_bg)
                                } else {
                                    s
                                }
                            })
                            .children_with_response(|ui| {
                                render_codicon(
                                    ui,
                                    icons,
                                    font_kinds,
                                    "clear-all",
                                    "×",
                                    13.0,
                                    if has_query { fg } else { muted.alpha(0.45) },
                                );
                            });
                        if has_query && clr_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        workbench_tooltip(
                            ui,
                            &clr_r,
                            "Clear Keybindings Search Input",
                            None,
                            Side::Bottom,
                            keymap,
                            when_ctx,
                        );
                        if has_query && clr_r.clicked() {
                            clear_clicked = true;
                        }

                        // Sort by Precedence icon.
                        let (_, sort_r) = ui
                            .container(
                                Style::row()
                                    .size(20, 20)
                                    .rounded(3)
                                    .bg(if sort_active {
                                        p.input_opt_active_bg
                                    } else {
                                        transparent()
                                    })
                                    .border(
                                        1,
                                        if sort_active {
                                            p.input_opt_active_border
                                        } else {
                                            transparent()
                                        },
                                    )
                                    .center(),
                            )
                            .hover(|s| {
                                if sort_active {
                                    s
                                } else {
                                    s.bg(p.input_opt_hover_bg)
                                }
                            })
                            .children_with_response(|ui| {
                                render_codicon(
                                    ui,
                                    icons,
                                    font_kinds,
                                    "sort-precedence",
                                    "⇅",
                                    13.0,
                                    if sort_active {
                                        p.input_opt_active_fg
                                    } else {
                                        muted
                                    },
                                );
                            });
                        if sort_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        workbench_tooltip(
                            ui,
                            &sort_r,
                            "Sort by Precedence",
                            None,
                            Side::Bottom,
                            keymap,
                            when_ctx,
                        );
                        if sort_r.clicked() {
                            toggle_sort_precedence = true;
                        }
                    },
                )
                .response;
                state.search_focused = resp.focused();
                if toggle_record_filter {
                    state.record_filter_active = !state.record_filter_active;
                }
                if clear_clicked {
                    state.query.clear();
                    state.record_filter_active = false;
                    state.mark_dirty();
                }
                if toggle_sort_precedence {
                    state.sort_by_precedence = !state.sort_by_precedence;
                    state.mark_dirty();
                }

                if let Some((is_err, ref msg)) = state.status_banner {
                    ui.text(msg)
                        .text_size(11)
                        .text_color(if is_err { err_fg } else { ok_fg });
                }

                // Inline `Change When Expression` strip (shows human-readable label, zero raw ID).
                if let Some(ref mut ew) = state.editing_when {
                    let mut commit_when = false;
                    let mut cancel_when = false;
                    ui.container(Style::row().w_fill().items_center().gap(8))
                        .children(|ui| {
                            ui.text(&ew.command_label).text_size(11).text_color(fg);
                            let w_resp = crate::vsc_ui::VscTextInput::show(
                                ui,
                                &mut ew.draft,
                                "e.g. editorTextFocus && !inQuickOpen",
                                0.0,
                                true,
                            )
                            .response;
                            if w_resp.submitted() {
                                commit_when = true;
                            }
                            let (_, save_r) = ui
                                .container(
                                    Style::row().h(24).px(8).rounded(4).center().bg(active_bg),
                                )
                                .children_with_response(|ui| {
                                    ui.text("Save").text_size(11).text_color(fg);
                                });
                            if save_r.clicked() {
                                commit_when = true;
                            }
                            let (_, cancel_r) = ui
                                .container(
                                    Style::row()
                                        .h(24)
                                        .px(8)
                                        .rounded(4)
                                        .center()
                                        .border(1, border),
                                )
                                .children_with_response(|ui| {
                                    ui.text("Cancel").text_size(11).text_color(muted);
                                });
                            if cancel_r.clicked() {
                                cancel_when = true;
                            }
                        });
                    if commit_when {
                        let ew_owned = state.editing_when.take().expect("present");
                        action = KeybindingsEditorAction::CommitWhen {
                            command: ew_owned.command,
                            key_chord: ew_owned.key_chord,
                            new_when: ew_owned.draft,
                        };
                    } else if cancel_when {
                        state.editing_when = None;
                    }
                }
            });

            // Column widths from `$VSCODE_SRC/.../keybindingsEditor.ts:479-513`.
            let table_w = ui.available_width() - 27.0;
            let col_widths = keybinding_column_widths(table_w);
            // Column header row (`headerRowHeight = 30`, no bottom border line).
            render_header_row(ui, bg, fg, nls, col_widths);

            // Keyboard row navigation + Enter to open centered recorder when unfocused.
            if !state.search_focused
                && !state.record_filter_active
                && state.recording.is_none()
                && state.editing_when.is_none()
            {
                if ui.key_pressed(Key::Down) && !state.rows.is_empty() {
                    state.selected_row = if state.has_selection {
                        (state.selected_row + 1).min(state.rows.len() - 1)
                    } else {
                        0
                    };
                    state.has_selection = true;
                    ensure_selected_visible(state);
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
                } else if ui.key_pressed(Key::Up) && !state.rows.is_empty() {
                    state.selected_row = state.selected_row.saturating_sub(1);
                    state.has_selection = true;
                    ensure_selected_visible(state);
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
                } else if ui.key_pressed(Key::Enter)
                    && let Some(row) = state.rows.get(state.selected_row)
                {
                    state.has_selection = true;
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
                    action = KeybindingsEditorAction::StartRecord(row.command, row.chord);
                } else if let Some(prefix) = state.type_nav.poll_ui(ui, std::time::Instant::now())
                    && let Some(hit) = crate::explorer::filter::find_type_nav_match(
                        state.rows.iter().map(|r| r.title.as_str()),
                        &prefix,
                    )
                {
                    state.selected_row = hit;
                    state.has_selection = true;
                    ensure_selected_visible(state);
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
                }
            }

            // Virtualized table body with exact `tableOddRowsBackgroundColor` zebra striping.
            let total_rows = state.rows.len();
            let viewport_h = state.last_viewport_h.max(520.0);
            let first_idx =
                ((state.scroll_y / ROW_HEIGHT).floor() as usize).min(total_rows.saturating_sub(1));
            let visible_count = ((viewport_h / ROW_HEIGHT).ceil() as usize) + 1;
            let end_idx = (first_idx + visible_count).min(total_rows);

            let (_, scroll_resp) = ui
                .container(Style::column().fill().pl(27).pt(1).overflow_hidden())
                .children_with_response(|ui| {
                    if total_rows == 0 {
                        ui.container(Style::row().w_fill().py(24))
                            .children(|ui| {
                                ui.text("No keybindings match your query.")
                                    .text_sm()
                                    .text_color(muted);
                            });
                        return;
                    }
                    for idx in first_idx..end_idx {
                        let is_selected = state.has_selection && idx == state.selected_row;
                        let is_hovered = prev_hovered_row == Some(idx);
                        let row = &state.rows[idx];
                        let row_act = render_row(
                            ui,
                            idx,
                            row,
                            is_selected,
                            is_hovered,
                            col_widths,
                            fg,
                            muted,
                            list_colors,
                            hover_bg,
                            icons,
                            font_kinds,
                            keymap,
                            when_ctx,
                        );
                        if row_act.hovered {
                            next_hovered_row = Some(idx);
                        }
                        if row_act.select {
                            state.selected_row = idx;
                            state.has_selection = true;
                        }
                        if row_act.action != KeybindingsEditorAction::None {
                            action = row_act.action;
                        }
                    }
                });
            state.last_viewport_h = scroll_resp.rect().h.max(120.0);
            if state.recording.is_none() && scroll_resp.hovered() && ui.input().scroll != 0.0 {
                let max_scroll =
                    ((total_rows as f32 * ROW_HEIGHT) - state.last_viewport_h).max(0.0);
                state.scroll_y = (state.scroll_y + ui.input().scroll).clamp(0.0, max_scroll);
            }
        });

    if prev_hovered_row != next_hovered_row {
        KB_HOVERED_ROW.with(|c| c.set(next_hovered_row));
        ui.request_repaint();
    }

    // Centered translucent-backdrop `Define Keybinding` modal recorder (`.defineKeybindingWidget`).
    if let Some(rec) = state.recording.as_ref() {
        let (dismiss, filter_query, modal_rect) =
            render_define_keybinding_modal(ui, rec, &pal, fg, muted, warn_fg);
        state.last_record_modal_rect = Some(modal_rect);
        if let Some(q) = filter_query {
            state.recording = None;
            state.query = q;
            state.mark_dirty();
        } else if dismiss {
            state.recording = None;
        }
    } else {
        state.last_record_modal_rect = None;
    }

    action
}

/// Renders the centered translucent-backdrop `.defineKeybindingWidget` modal card.
/// Returns `(dismiss_requested, optional_conflict_filter_query, card_rect)`.
fn render_define_keybinding_modal(
    ui: &mut Ui<'_>,
    rec: &RecordKeysState,
    pal: &VscPalette,
    fg: Color,
    muted: Color,
    warn_fg: Color,
) -> (bool, Option<String>, cpui::Rect) {
    let (win_w, win_h) = ui.window_size();
    // Exact upstream `DefineKeybindingWidget` (`keybindingWidgets.ts:138`, `keybindings.css:7`):
    // `WIDTH=400 + 20px pad + 2px border = 422`, `HEIGHT=110 + 20px pad + 2px border = 132`,
    // centered vertically inside the `Preferences` modal body (`y=373..504` at `1280×800`).
    let card_w = 422.0_f32.min((win_w - 32.0).max(260.0));
    let conflict_lines = rec.conflicts.len().min(3) as f32;
    let card_h = if rec.conflicts.is_empty() {
        132.0
    } else {
        152.0 + conflict_lines * 18.0
    };
    let card_x = ((win_w - card_w) * 0.5).max(8.0);
    let card_y = ((win_h - card_h) * 0.5 + 39.0).max(8.0);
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
            .pt(14)
            .pb(10)
            .gap(10)
            .children_with_response(|ui| {
                // Prompt matching VS Code `.defineKeybindingWidget .message`.
                ui.container(Style::row().w_fill().center()).children(|ui| {
                    ui.text(DEFINE_KEYBINDING_PROMPT)
                        .text_size(13)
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
                            ui.text(link_label)
                                .text_size(11)
                                .text_color(warn_fg);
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

fn ensure_selected_visible(state: &mut KeybindingsEditorState) {
    let top = state.selected_row as f32 * ROW_HEIGHT;
    let bottom = top + ROW_HEIGHT;
    let vh = state.last_viewport_h.max(ROW_HEIGHT * 4.0);
    if top < state.scroll_y {
        state.scroll_y = top;
    } else if bottom > state.scroll_y + vh {
        state.scroll_y = bottom - vh;
    }
}

fn keybinding_column_widths(table_w: f32) -> (f32, f32, f32, f32) {
    // Exact weights from `$VSCODE_SRC/.../keybindingsEditor.ts:479-513`.
    let usable = (table_w - 40.0).max(200.0);
    let col_cmd = (usable * 0.30).round();
    let col_key = (usable * 0.20).round();
    let col_when = (usable * 0.35).round();
    let col_src = (usable - col_cmd - col_key - col_when).max(60.0);
    (col_cmd, col_key, col_when, col_src)
}

fn render_header_row(
    ui: &mut Ui<'_>,
    bg: Color,
    fg: Color,
    nls: &rscode_workspace::nls::NlsCatalog,
    (col_cmd, col_key, col_when, col_src): (f32, f32, f32, f32),
) {
    use crate::nls::keys as nk;
    // VS Code `keybindingTable.headerBackground` = `transparent(foreground, 0.04)`.
    let header_bg = fg.alpha(0.04);
    ui.container(Style::column().w_fill().pl(27).bg(bg))
        .children(|ui| {
            ui.container(
                Style::row()
                    .w_fill()
                    .h(30)
                    .items_center()
                    .bg(header_bg),
            )
            .children(|ui| {
                // Fixed 40px actions column (`minimumWidth: 40, maximumWidth: 40`).
                ui.container(Style::row().w(40).h(1)).children(|_| {});
                ui.container(Style::row().w(col_cmd).pl(10)).children(|ui| {
                    ui.text(nls.lookup_plain(nk::KB_COL_COMMAND))
                        .text_size(13)
                        .font_semibold()
                        .text_color(fg);
                });
                ui.container(Style::row().w(col_key).pl(10)).children(|ui| {
                    ui.text(nls.lookup_plain(nk::KB_COL_KEYBINDING))
                        .text_size(13)
                        .font_semibold()
                        .text_color(fg);
                });
                ui.container(Style::row().w(col_when).pl(10)).children(|ui| {
                    ui.text(nls.lookup_plain(nk::KB_COL_WHEN))
                        .text_size(13)
                        .font_semibold()
                        .text_color(fg);
                });
                ui.container(Style::row().w(col_src).pl(10)).children(|ui| {
                    ui.text(nls.lookup_plain(nk::KB_COL_SOURCE))
                        .text_size(13)
                        .font_semibold()
                        .text_color(fg);
                });
            });
        });
}

struct RowOutcome {
    select: bool,
    hovered: bool,
    action: KeybindingsEditorAction,
}

#[allow(clippy::too_many_arguments)]
fn render_row(
    ui: &mut Ui<'_>,
    idx: usize,
    row: &KeybindingRow,
    is_selected: bool,
    is_hovered: bool,
    (col_cmd, col_key, col_when, col_src): (f32, f32, f32, f32),
    fg: Color,
    muted: Color,
    list_colors: crate::focus_zone::ListFocusColors,
    hover_bg: Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &rscode_workspace::KeychordMachine,
    when_ctx: rscode_workspace::WhenContext,
) -> RowOutcome {
    let mut action = KeybindingsEditorAction::None;
    let mut pencil_clicked = false;
    let row_visual = crate::focus_zone::row_visual_state(
        crate::focus_zone::FocusZone::Keybindings,
        is_selected,
        is_selected,
        crate::focus_zone::ContextMenuTarget::KeybindingsRow(idx),
    );
    // VS Code `keybindingTable.rowsBackground` = `transparent(foreground, 0.04)` on odd rows.
    let zebra_bg = if idx % 2 == 1 && row_visual == crate::focus_zone::RowVisualState::None {
        fg.alpha(0.04)
    } else {
        transparent()
    };
    let (row_bg, row_border) = match row_visual {
        crate::focus_zone::RowVisualState::ActiveFocused => {
            (list_colors.active_selection_bg, list_colors.focus_border)
        }
        crate::focus_zone::RowVisualState::InactiveBlurred => {
            (list_colors.inactive_selection_bg, transparent())
        }
        crate::focus_zone::RowVisualState::None => (transparent(), transparent()),
    };
    // The table stripe spans the full width. Keep the M22 trailing inset for interactive rows.
    let band = Style::column().w_fill().bg(zebra_bg).pr(26);
    let (_, resp) = ui.container(band).children(|ui| ui.container(
            Style::row()
                .w_fill()
                .h(ROW_HEIGHT)
                .border(1, row_border)
                .items_center()
                .bg(row_bg),
        )
        .hover(|s| {
            if row_visual == crate::focus_zone::RowVisualState::None {
                s.bg(hover_bg)
            } else {
                s
            }
        })
        .children_with_response(|ui| {
            // Fixed 40px actions column (`pl(20)` on col 0 per `keybindingsEditor.css:259`).
            let show_pencil = is_hovered || is_selected;
            let (_, edit_r) = ui
                .container(Style::row().w(40).h(ROW_HEIGHT).pl(20).items_center())
                .hover(|s| {
                    if show_pencil {
                        s.bg(hover_bg)
                    } else {
                        s
                    }
                })
                .children_with_response(|ui| {
                    if show_pencil {
                        render_codicon(ui, icons, font_kinds, "edit", "✎", 12.0, muted);
                    }
                });
            if show_pencil {
                if edit_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                workbench_tooltip(
                    ui,
                    &edit_r,
                    "Change Keybinding",
                    None,
                    Side::Right,
                    keymap,
                    when_ctx,
                );
                if edit_r.clicked() {
                    pencil_clicked = true;
                }
            }

            // Clean human-readable command title only — zero raw `CommandId` string leak.
            ui.container(Style::row().w(col_cmd).pl(10).items_center().overflow_hidden())
                .children(|ui| {
                    ui.text(&row.title).text_size(13).text_color(fg).truncate();
                });
            ui.container(Style::row().w(col_key).pl(10).gap(4).items_center())
                .children(|ui| {
                    if !row.key_display.is_empty() {
                        crate::vsc_ui::VscKeybindingLabel::show(ui, &row.key_display);
                    }
                });
            ui.container(Style::row().w(col_when).pl(10).items_center().overflow_hidden())
                .children(|ui| {
                    if !row.raw_when.is_empty() {
                        ui.text(&row.raw_when).text_size(13).text_color(muted).truncate();
                    }
                });
            ui.container(Style::row().w((col_src - 26.0).max(0.0)).pl(10).items_center().overflow_hidden())
                .children(|ui| {
                    ui.text(row.source.label()).text_size(13).text_color(muted);
                });
        }));

    let mut select = false;
    if resp.secondary_clicked() {
        select = true;
        crate::focus_zone::lock_context_menu_target(
            crate::focus_zone::FocusZone::Keybindings,
            crate::focus_zone::ContextMenuTarget::KeybindingsRow(idx),
        );
    }
    if pencil_clicked {
        select = true;
        crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
        action = KeybindingsEditorAction::StartRecord(row.command, row.chord);
    } else if resp.clicked() {
        select = true;
        crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
    }
    if resp.double_clicked() {
        select = true;
        crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
        action = KeybindingsEditorAction::StartRecord(row.command, row.chord);
    }

    let mut routes: Vec<(usize, KeybindingsEditorAction)> = Vec::new();
    let chosen = crate::vsc_ui::vsc_context_menu(ui, &resp, |menu| {
        routes.push((
            menu.item("Change Keybinding").id(),
            KeybindingsEditorAction::StartRecord(row.command, row.chord),
        ));
        let remove_id = menu
            .item("Remove Keybinding")
            .disabled(row.chord.is_none())
            .id();
        if let Some(ch) = row.chord {
            routes.push((
                remove_id,
                KeybindingsEditorAction::RemoveBinding {
                    command: row.command,
                    chord: ch,
                    source: row.source,
                },
            ));
        }
        routes.push((
            menu.item("Reset Keybinding").id(),
            KeybindingsEditorAction::ResetBinding {
                command: row.command,
            },
        ));
        let when_id = menu
            .item("Change When Expression")
            .disabled(row.chord.is_none())
            .id();
        if let Some(ch) = row.chord {
            routes.push((
                when_id,
                KeybindingsEditorAction::StartEditWhen {
                    command: row.command,
                    chord: ch,
                    current_when: row.raw_when.clone(),
                },
            ));
        }
        menu.separator();
        routes.push((
            menu.item("Copy Command ID").id(),
            KeybindingsEditorAction::CopyCommandId(row.command),
        ));
    });
    if let Some(target_id) = chosen
        && let Some((_, act)) = routes.into_iter().find(|(id, _)| *id == target_id)
    {
        action = act;
    }

    RowOutcome {
        select,
        hovered: resp.hovered(),
        action,
    }
}
