//! Pure-CPU virtualized table renderer, `@source:` / key-lookup search bar, Record Keys
//! overlay, and row context menu for the Keyboard Shortcuts Editor (`DRS-321`).

use cpui::{Color, CursorIcon, Key, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::CommandRegistry;

use super::record::RecordKeyOutcome;
use super::{KeybindingRow, KeybindingsEditorAction, KeybindingsEditorState};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

/// Fixed row height used for virtualized scrolling (zero steady-frame layout churn).
pub const ROW_HEIGHT: f32 = 26.0;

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
    let fg = to_cpui_color(c.editor_fg);
    let muted = to_cpui_color(c.tab_inactive_fg);
    let border = to_cpui_color(c.tab_border);
    let surface = to_cpui_color(c.side_bar_bg);
    let list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);
    let active_bg = list_colors.active_selection_bg;
    let hover_bg = to_cpui_color(c.list_hover_bg);
    let warn_fg = to_cpui_color(c.editor_warning_fg);
    let warn_bg = warn_fg.alpha(0.14);
    let err_fg = to_cpui_color(c.editor_error_fg);
    let ok_fg = to_cpui_color(c.tab_active_border_top);

    // Handle active Record Keys modal input first so shortcuts are captured before navigation.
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
    }

    // Handle inline `Change When Expression` input cancel on Escape.
    if state.editing_when.is_some() && ui.key_pressed(Key::Escape) {
        state.editing_when = None;
    }

    ui.container(Style::column().fill().bg(bg).overflow_hidden())
        .children(|ui| {
            // Top header + search bar + Open JSON button.
            ui.container(
                Style::column()
                    .w_fill()
                    .px(16)
                    .py(12)
                    .gap(8)
                    .bg(surface),
            )
            .children(|ui| {
                ui.container(Style::row().w_fill().items_center().gap(8))
                    .children(|ui| {
                        let focus_search = state.focus_search_pending;
                        state.focus_search_pending = false;
                        let placeholder = if nls.is_empty() {
                            "Type to search in keybindings (e.g. @source:user or \"cmd+k\")"
                        } else {
                            nls.lookup_plain(crate::nls::keys::KB_SEARCH_PLACEHOLDER)
                        };
                        let resp = crate::vsc_ui::VscTextInput::show_clearable(
                            ui,
                            &mut state.query,
                            placeholder,
                            0.0,
                            focus_search,
                        )
                        .response;
                        state.search_focused = resp.focused();

                        let (_, json_resp) = ui
                            .container(
                                Style::row()
                                    .h(26)
                                    .px(8)
                                    .gap(4)
                                    .rounded(4)
                                    .items_center()
                                    .bg(transparent())
                                    .border(1, border),
                            )
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, "go-to-file", "{}", 13.0, fg);
                                ui.text("Open JSON").text_size(11).text_color(fg);
                            });
                        if json_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if json_resp.clicked() {
                            action = KeybindingsEditorAction::OpenKeybindingsJson;
                        }
                    });

                if let Some((is_err, ref msg)) = state.status_banner {
                    ui.text(msg)
                        .text_size(11)
                        .text_color(if is_err { err_fg } else { ok_fg });
                }

                // Record Keys live capture & conflict warning strip.
                if let Some(ref rec) = state.recording {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .px(12)
                            .py(10)
                            .gap(6)
                            .rounded(6)
                            .bg(if rec.conflicts.is_empty() { bg } else { warn_bg })
                            .border(1, if rec.conflicts.is_empty() { border } else { warn_fg }),
                    )
                    .children(|ui| {
                        ui.container(Style::row().w_fill().items_center().gap(8))
                            .children(|ui| {
                                ui.text("Recording:")
                                    .text_size(11)
                                    .text_color(muted);
                                ui.text(&rec.command_label)
                                    .text_size(11)
                                    .text_color(fg);
                                if rec.captured_display.is_empty() {
                                    let rec_prompt = if nls.is_empty() {
                                        "Press desired key combination (1 or 2 steps), then Enter. Escape cancels."
                                    } else {
                                        nls.lookup_plain(crate::nls::keys::KB_RECORD_PLACEHOLDER)
                                    };
                                    ui.text(rec_prompt)
                                        .text_size(11)
                                        .text_color(muted);
                                } else {
                                    crate::vsc_ui::VscKeybindingLabel::show(
                                        ui,
                                        &rec.captured_display,
                                    );
                                    ui.text("Enter to save · Escape to cancel")
                                        .text_size(11)
                                        .text_color(muted);
                                }
                            });
                        if !rec.conflicts.is_empty() {
                            ui.text(format!(
                                "{} existing command(s) have this keybinding with overlapping when context:",
                                rec.conflicts.len()
                            ))
                            .text_size(11)
                            .text_color(warn_fg);
                            for conflict in &rec.conflicts {
                                ui.container(Style::row().gap(8).items_center())
                                    .children(|ui| {
                                        ui.text(&conflict.label).text_size(11).text_color(fg);
                                        ui.text(conflict.command.0).text_size(11).text_color(muted);
                                        ui.text(&conflict.when_label).text_size(11).text_color(warn_fg);
                                        ui.text(conflict.source.label())
                                            .text_size(11)
                                            .text_color(muted);
                                    });
                            }
                        }
                    });
                }

                // Inline `Change When Expression` strip.
                if let Some(ref mut ew) = state.editing_when {
                    let mut commit_when = false;
                    let mut cancel_when = false;
                    ui.container(Style::row().w_fill().items_center().gap(8))
                        .children(|ui| {
                            ui.text(ew.command.0).text_size(11).text_color(fg);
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

            ui.container(Style::row().w_fill().h(1).bg(border))
                .children(|_| {});

            // Column header row.
            render_header_row(ui, bg, muted, border, nls);

            // Keyboard row navigation + Enter to record when search bar is unfocused.
            if !state.search_focused && state.recording.is_none() && state.editing_when.is_none() {
                if ui.key_pressed(Key::Down) && !state.rows.is_empty() {
                    state.selected_row = (state.selected_row + 1).min(state.rows.len() - 1);
                    ensure_selected_visible(state);
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
                } else if ui.key_pressed(Key::Up) && !state.rows.is_empty() {
                    state.selected_row = state.selected_row.saturating_sub(1);
                    ensure_selected_visible(state);
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
                } else if ui.key_pressed(Key::Enter)
                    && let Some(row) = state.rows.get(state.selected_row)
                {
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
                    action = KeybindingsEditorAction::StartRecord(row.command, row.chord);
                } else if let Some(prefix) = state.type_nav.poll_ui(ui, std::time::Instant::now())
                    && let Some(hit) = crate::explorer::filter::find_type_nav_match(
                        state.rows.iter().map(|r| r.title.as_str()),
                        &prefix,
                    )
                {
                    state.selected_row = hit;
                    ensure_selected_visible(state);
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
                }
            }

            // Virtualized table body.
            let total_rows = state.rows.len();
            let viewport_h = state.last_viewport_h.max(260.0);
            let first_idx =
                ((state.scroll_y / ROW_HEIGHT).floor() as usize).min(total_rows.saturating_sub(1));
            let visible_count = ((viewport_h / ROW_HEIGHT).ceil() as usize) + 1;
            let end_idx = (first_idx + visible_count).min(total_rows);

            let (_, scroll_resp) = ui
                .container(Style::column().fill().overflow_hidden())
                .children_with_response(|ui| {
                    if total_rows == 0 {
                        ui.container(Style::row().w_fill().px(16).py(24))
                            .children(|ui| {
                                ui.text("No keybindings match your query.")
                                    .text_sm()
                                    .text_color(muted);
                            });
                        return;
                    }
                    for idx in first_idx..end_idx {
                        let is_selected = idx == state.selected_row;
                        let row = &state.rows[idx];
                        let row_act =
                            render_row(ui, idx, row, is_selected, fg, muted, list_colors, hover_bg);
                        if row_act.select {
                            state.selected_row = idx;
                        }
                        if row_act.action != KeybindingsEditorAction::None {
                            action = row_act.action;
                        }
                    }
                });
            state.last_viewport_h = scroll_resp.rect().h.max(120.0);
            if scroll_resp.hovered() && ui.input().scroll != 0.0 {
                let max_scroll =
                    ((total_rows as f32 * ROW_HEIGHT) - state.last_viewport_h).max(0.0);
                state.scroll_y = (state.scroll_y + ui.input().scroll).clamp(0.0, max_scroll);
            }
        });

    action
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

fn render_header_row(
    ui: &mut Ui<'_>,
    bg: Color,
    muted: Color,
    border: Color,
    nls: &rscode_workspace::nls::NlsCatalog,
) {
    use crate::nls::keys as nk;
    ui.container(
        Style::row()
            .w_fill()
            .h(24)
            .px(16)
            .gap(12)
            .items_center()
            .bg(bg),
    )
    .children(|ui| {
        ui.container(Style::row().w(340)).children(|ui| {
            ui.text(nls.lookup_plain(nk::KB_COL_COMMAND)).text_size(11).text_color(muted);
        });
        ui.container(Style::row().w(180)).children(|ui| {
            ui.text(nls.lookup_plain(nk::KB_COL_KEYBINDING)).text_size(11).text_color(muted);
        });
        ui.container(Style::row().w_fill()).children(|ui| {
            ui.text(nls.lookup_plain(nk::KB_COL_WHEN)).text_size(11).text_color(muted);
        });
        ui.container(Style::row().w(90)).children(|ui| {
            ui.text(nls.lookup_plain(nk::KB_COL_SOURCE)).text_size(11).text_color(muted);
        });
    });
    ui.container(Style::row().w_fill().h(1).bg(border))
        .children(|_| {});
}

struct RowOutcome {
    select: bool,
    action: KeybindingsEditorAction,
}

#[allow(clippy::too_many_arguments)]
fn render_row(
    ui: &mut Ui<'_>,
    idx: usize,
    row: &KeybindingRow,
    is_selected: bool,
    fg: Color,
    muted: Color,
    list_colors: crate::focus_zone::ListFocusColors,
    hover_bg: Color,
) -> RowOutcome {
    let mut action = KeybindingsEditorAction::None;
    let row_visual = crate::focus_zone::row_visual_state(
        crate::focus_zone::FocusZone::Keybindings,
        is_selected,
        is_selected,
        crate::focus_zone::ContextMenuTarget::KeybindingsRow(idx),
    );
    let (row_bg, row_border) = match row_visual {
        crate::focus_zone::RowVisualState::ActiveFocused => {
            (list_colors.active_selection_bg, list_colors.focus_border)
        }
        crate::focus_zone::RowVisualState::InactiveBlurred => {
            (list_colors.inactive_selection_bg, transparent())
        }
        crate::focus_zone::RowVisualState::None => (transparent(), transparent()),
    };
    let (_, resp) = ui
        .container(
            Style::row()
                .w_fill()
                .h(ROW_HEIGHT)
                .px(16)
                .gap(12)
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
            ui.container(Style::row().w(340).gap(6).items_center().overflow_hidden())
                .children(|ui| {
                    ui.text(&row.title).text_size(11).text_color(fg).truncate();
                    ui.text(row.command.0).text_size(11).text_color(muted).truncate();
                });
            ui.container(Style::row().w(180).gap(4).items_center())
                .children(|ui| {
                    if !row.key_display.is_empty() {
                        crate::vsc_ui::VscKeybindingLabel::show(ui, &row.key_display);
                    }
                });
            ui.container(Style::row().w_fill().items_center().overflow_hidden())
                .children(|ui| {
                    if !row.raw_when.is_empty() {
                        ui.text(&row.raw_when).text_size(11).text_color(muted).truncate();
                    }
                });
            ui.container(Style::row().w(90).items_center())
                .children(|ui| {
                    ui.text(row.source.label()).text_size(11).text_color(muted);
                });
        });

    let mut select = false;
    if resp.secondary_clicked() {
        select = true;
        crate::focus_zone::lock_context_menu_target(
            crate::focus_zone::FocusZone::Keybindings,
            crate::focus_zone::ContextMenuTarget::KeybindingsRow(idx),
        );
    }
    if resp.clicked() {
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

    RowOutcome { select, action }
}
