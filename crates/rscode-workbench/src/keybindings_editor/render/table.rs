use cpui::{Color, CursorIcon, Side, Style, Ui};
use rscode_theme::VsCodeIconTheme;

use super::ROW_HEIGHT;
use super::super::{KeybindingRow, KeybindingsEditorAction, KeybindingsEditorState};
use crate::tooltip::workbench_tooltip;
use crate::{WorkbenchFontKinds, render_codicon, transparent};

pub(super) fn ensure_selected_visible(state: &mut KeybindingsEditorState) {
    let top = state.selected_row as f32 * ROW_HEIGHT;
    let bottom = top + ROW_HEIGHT;
    let vh = state.last_viewport_h.max(ROW_HEIGHT * 4.0);
    if top < state.scroll_y {
        state.scroll_y = top;
    } else if bottom > state.scroll_y + vh {
        state.scroll_y = bottom - vh;
    }
}

pub(super) fn keybinding_column_widths(table_w: f32) -> (f32, f32, f32, f32) {
    // Exact weights from `$VSCODE_SRC/.../keybindingsEditor.ts:479-513`.
    // tableWidget.ts:205–206 weights use the whole split view, then clamp the actions column.
    let usable = table_w.max(200.0);
    let col_cmd = (usable * 0.30).round();
    let col_key = (usable * 0.20).round();
    let col_when = (usable * 0.35).round();
    let col_src = (usable - 40.0 - col_cmd - col_key - col_when).max(60.0);
    (col_cmd, col_key, col_when, col_src)
}

pub(super) fn render_header_row(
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

pub(super) struct RowOutcome {
    pub(super) select: bool,
    pub(super) hovered: bool,
    pub(super) action: KeybindingsEditorAction,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_row(
    ui: &mut Ui<'_>,
    idx: usize,
    row: &KeybindingRow,
    is_selected: bool,
    recording: bool,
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
    let row_visual = if recording && is_selected {
        crate::focus_zone::RowVisualState::InactiveBlurred
    } else {
        row_visual
    };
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
                        ui.text(&row.raw_when).mono().text_size(12).text_color(fg.alpha(0.8)).truncate();
                    }
                });
            ui.container(Style::row().w((col_src - 26.0).max(0.0)).pl(10).items_center().overflow_hidden())
                .children(|ui| {
                    ui.text(row.source.label()).text_size(13).text_color(fg);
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
