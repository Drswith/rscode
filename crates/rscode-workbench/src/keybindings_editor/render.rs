//! Pure-CPU virtualized table renderer, `@source:` / key-lookup search bar with inline filter
//! icons, centered translucent-backdrop `Define Keybinding` modal recorder, zebra striping, hover
//! pencil edit icon, and row context menu for the Keyboard Shortcuts Editor (`DRS-321`, `DRS-351`).

mod recorder;
mod table;

use std::cell::Cell;

use recorder::render_define_keybinding_modal;
use table::{ensure_selected_visible, keybinding_column_widths, render_header_row, render_row};

use cpui::{CursorIcon, Key, Side, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::CommandRegistry;

use super::record::{RecordKeyOutcome, cpui_shortcut_to_key_stroke};
use super::{KeybindingsEditorAction, KeybindingsEditorState};
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::VscPalette;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

/// Fixed row height used for virtualized scrolling (`24px` matching live Electron `1.151.1`).
pub const ROW_HEIGHT: f32 = 24.0;

/// Exact prompt shown inside the centered `.defineKeybindingWidget` modal recorder.
pub const DEFINE_KEYBINDING_PROMPT: &str = "Press desired key combination and then press ENTER.";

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
    let active_bg = to_cpui_color(c.list_active_selection_bg);
    let hover_bg = to_cpui_color(c.list_hover_bg);
    let warn_fg = to_cpui_color(c.editor_warning_fg);
    let err_fg = to_cpui_color(c.editor_error_fg);
    let ok_fg = to_cpui_color(c.tab_active_border_top);
    let pal = VscPalette::current();
    let when_ctx = rscode_workspace::WhenContext::empty();
    let prev_hovered_row = KB_HOVERED_ROW.with(Cell::get);
    let mut next_hovered_row: Option<usize> = None;
    let editing_binding = state.recording.is_some() || state.editing_when.is_some();

    // Handle active centered `Define Keybinding` modal input first so shortcuts are captured
    // before table navigation or inline search recording.
    if let Some(mut rec) = state.recording.take() {
        match rec.poll_ui_input(ui, keymap, registry, keymap.platform()) {
            RecordKeyOutcome::Canceled => state.edit_target = None,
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
        state.edit_target = None;
    }

    ui.container(Style::column().fill().bg(bg).overflow_hidden())
        .children(|ui| {
            // Top search bar with inline `Record Keys`, `Sort by Precedence`, and `Clear` icons.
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
                    "Type to search in keybindings"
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
                        // keybindingsEditor.css: 10px inset and 4px margins, including the input’s 2px gap.
                        let (_, rec_r) = ui
                            .container(
                                Style::row()
                                    .size(22, 22)
                                    .mr(4 - 2)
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
                                    16.0,
                                    if record_active {
                                        p.input_opt_active_fg
                                    } else {
                                        p.icon_fg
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

                        // Sort by Precedence icon.
                        let (_, sort_r) = ui
                            .container(
                                Style::row()
                                    .size(22, 22)
                                    .mr(4 - 2)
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
                                    16.0,
                                    if sort_active {
                                        p.input_opt_active_fg
                                    } else {
                                        p.icon_fg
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

                        // Clear Keybindings Search Input icon.
                        let (_, clr_r) = ui
                            .container(Style::row().size(22, 22).mr(10 + 4).rounded(3).center())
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
                                    16.0,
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
                        state.edit_target = None;
                    }
                }
            });

            // Column widths from `$VSCODE_SRC/.../keybindingsEditor.ts:479-513`.
            let table_w = ui.available_width() - table::TABLE_INSET;
            let col_widths = keybinding_column_widths(table_w);
            // Column header row (`headerRowHeight = 30`, no bottom border line).
            render_header_row(ui, bg, fg, nls, col_widths);

            // Keyboard row navigation + Enter to open centered recorder when unfocused.
            // Enter that finishes a nested input must not immediately reopen the recorder.
            let row_keys_active = !editing_binding && state.row_keys_active();
            let pending = state.pending_row_key.take();
            if row_keys_active {
                if let Some(key) = pending && let Some(row) = state.rows.get(state.selected_row) {
                    action = key.run(row, ui);
                } else if ui.key_pressed(Key::Down) && !state.rows.is_empty() {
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
                .container(Style::column().fill().pl(table::TABLE_INSET).pt(1).overflow_hidden())
                .children_with_response(|ui| {
                    if total_rows == 0 {
                        ui.container(Style::row().w_fill().py(24)).children(|ui| {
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
                            state.row_actions_enabled(),
                            keymap,
                            state.row_context,
                            state.recording.is_some(),
                            is_hovered,
                            col_widths,
                            fg,
                            muted,
                            list_colors,
                            hover_bg,
                            icons,
                            font_kinds,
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
        let (dismiss, filter_query, modal_rect) = render_define_keybinding_modal(
            ui,
            rec,
            &pal,
            pal.editor_widget_fg,
            muted,
            warn_fg,
            state.modal_open.then_some(state.modal_maximized),
        );
        state.last_record_modal_rect = Some(modal_rect);
        if let Some(q) = filter_query {
            state.recording = None;
            state.edit_target = None;
            state.query = q;
            state.mark_dirty();
        } else if dismiss {
            state.recording = None;
            state.edit_target = None;
        }
    } else {
        state.last_record_modal_rect = None;
    }

    action
}
