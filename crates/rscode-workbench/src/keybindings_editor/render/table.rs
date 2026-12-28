use cpui::{Color, CursorIcon, Side, Style, Ui};
use rscode_theme::VsCodeIconTheme;

use super::ROW_HEIGHT;
use super::super::{KeybindingRow, KeybindingsEditorAction, KeybindingsEditorState};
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
    // tableWidget.ts:125 and keybindingsEditor.ts:479–513. SplitView distributes
    // the fixed actions column's deficit from right to left, down to each minimum.
    let mut remaining = table_w - 40.0;
    let mut column = |weight: f32, following: f32| {
        let width = (table_w * weight).round().min(remaining - following * 120.0).max(120.0);
        remaining -= width;
        width
    };
    (column(0.30, 3.0), column(0.20, 2.0), column(0.35, 1.0), remaining.max(120.0))
}

#[test]
fn keybinding_table_reserves_minimum_source_width() {
    assert_eq!(keybinding_column_widths(995.0), (299.0, 199.0, 337.0, 120.0));
    assert_eq!(keybinding_column_widths(1200.0), (360.0, 240.0, 420.0, 140.0));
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
            // keybindingsEditor.css:109–128,259 and keybindingsEditor.ts:891–918.
            // Only the action itself is a target. Preserve the command text inset
            // when the 16px glyph plus action-bar padding exceeds the 40px column.
            let show_action = is_hovered || is_selected;
            let (icon, fallback, label) = if row.chord.is_some() {
                ("edit", "✎", "Change Keybinding")
            } else {
                ("add", "+", "Add Keybinding")
            };
            ui.container(Style::row().w(20)).children(|_| {});
            let (_, edit_r) = ui
                .container(Style::row().size(22, 22).center().rounded(4))
                .hover(|s| if show_action {
                    s.bg(crate::vsc_ui::VscPalette::current().toolbar_hover_bg)
                } else {
                    s
                })
                .children_with_response(|ui| {
                    if show_action {
                        render_codicon(ui, icons, font_kinds, icon, fallback, 16.0, muted);
                    }
                });
            if show_action {
                if edit_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                crate::vsc_ui::VscHoverTooltip::show_attached(
                    ui, &edit_r, label, Some("Enter"), Side::Right,
                );
                pencil_clicked = edit_r.clicked();
            }

            // Clean human-readable command title only — zero raw `CommandId` string leak.
            ui.container(Style::row().w(col_cmd - 2.0).pl(8).items_center().overflow_hidden())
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
            menu.item(if row.chord.is_some() { "Change Keybinding" } else { "Add Keybinding" }).id(),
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
