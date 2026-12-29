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

pub(super) const TABLE_INSET: f32 = 27. + ROW_BORDER;
const ACTION_COLUMN: f32 = 40.;
// Row content already starts inside the 1px selection border.
const ROW_BORDER: f32 = 1.;
const ACTION_INSET: f32 = 20.;

pub(super) fn keybinding_column_widths(table_w: f32) -> (f32, f32, f32, f32) {
    // tableWidget.ts:125 and keybindingsEditor.ts:479–513. SplitView distributes
    // the fixed actions column's deficit from right to left, down to each minimum.
    let mut remaining = table_w - ACTION_COLUMN;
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
    ui.container(Style::column().w_fill().pl(TABLE_INSET).bg(bg))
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
                ui.container(Style::row().w(ACTION_COLUMN).h(1)).children(|_| {});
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

// keybindingsEditor.ts:760–777. Enter defines the selected row, never an additional binding.
fn define_item(menu: &mut crate::vsc_ui::VscMenuBuilder, bound: bool, row_keys_active: bool) -> usize {
    let mut item = menu.item(if bound { "Change Keybinding..." } else { "Add Keybinding..." });
    if row_keys_active {
        item = item.shortcut("Enter");
    }
    item.id()
}

#[test]
fn enter_hint_tracks_the_row_recorder() {
    use crate::vsc_ui::{VscMenuBuilder, VscMenuEntry};
    for (bound, label) in [(true, "Change Keybinding..."), (false, "Add Keybinding...")] {
        for active in [false, true] {
            let mut menu = VscMenuBuilder::new();
            define_item(&mut menu, bound, active);
            let entries = menu.into_entries();
            let [VscMenuEntry::Item { label: actual, shortcut, .. }] = entries.as_slice() else {
                panic!("expected the recorder action");
            };
            assert_eq!(actual, label);
            assert_eq!(shortcut.as_deref(), active.then_some("Enter"));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_row(
    ui: &mut Ui<'_>,
    idx: usize,
    row: &KeybindingRow,
    is_selected: bool,
    row_keys_active: bool,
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
    // The table stripe spans the full width. Keep the M22 trailing inset for interactive rows.
    let band = Style::column().w_fill().bg(zebra_bg).pr(26);
    let (_, resp) = ui.container(band).children(|ui| ui.container(
            list_colors.row(row_visual, Style::row().border(ROW_BORDER, transparent()))
                .w_fill()
                .h(ROW_HEIGHT)
                .items_center(),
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
            // The table cell clips the end of the action to the column edge.
            let show_action = is_hovered || is_selected;
            let (icon, fallback, label) = if row.chord.is_some() {
                ("edit", "✎", "Change Keybinding")
            } else {
                ("add", "+", "Add Keybinding")
            };
            ui.container(Style::row().w(ACTION_INSET - ROW_BORDER)).children(|_| {});
            let (_, edit_r) = ui
                .container(Style::row().size(ACTION_COLUMN - ACTION_INSET, 22.).pl(2).center().rounded(4))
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
            let bounds = crate::vsc_ui::pixel_bounds(edit_r.rect());
            if show_action {
                if is_hovered && ui.pointer().is_some_and(|(x, y)| bounds.contains(x, y)) {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                crate::vsc_ui::VscHoverTooltip::show_in_bounds(
                    ui, &edit_r, bounds, label, Some("Enter"), Side::Right,
                );
            }
            pencil_clicked = crate::vsc_ui::VscButton::clicked_inside(ui, &edit_r, show_action);

            // Clean human-readable command title only — zero raw `CommandId` string leak.
            ui.container(Style::row().w(col_cmd + ROW_BORDER).pl(10. + ROW_BORDER).items_center().overflow_hidden())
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
    let mut copy = None;
    let mut copy_title = None;
    let chosen = crate::vsc_ui::vsc_context_menu(ui, &resp, |menu| {
        copy = Some(menu.item("Copy").id());
        routes.push((
            menu.item("Copy Command ID").id(),
            KeybindingsEditorAction::CopyCommandId(row.command),
        ));
        copy_title = Some(menu.item("Copy Command Title").disabled(row.title.is_empty()).id());
        menu.separator();
        routes.push((
            define_item(menu, row.chord.is_some(), row_keys_active),
            KeybindingsEditorAction::StartRecord(row.command, row.chord),
        ));
        if row.chord.is_some() {
            routes.push((
                menu.item("Add Keybinding...").id(),
                KeybindingsEditorAction::StartRecord(row.command, None),
            ));
        }
        menu.separator();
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
        let can_reset = row.source == rscode_workspace::KeybindingSource::User;
        let reset_id = menu.item("Reset Keybinding").disabled(!can_reset).id();
        if can_reset {
            routes.push((reset_id, KeybindingsEditorAction::ResetBinding { command: row.command }));
        }
        menu.separator();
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
        let same = menu.item("Show Same Keybindings").disabled(row.chord.is_none()).id();
        if let Some(chord) = row.chord {
            routes.push((same, KeybindingsEditorAction::ShowSame(chord)));
        }
    });
    if let Some(target_id) = chosen {
        if chosen == copy {
            ui.copy_text(copied_binding(row));
        } else if chosen == copy_title {
            ui.copy_text(&row.title);
        } else if let Some((_, act)) = routes.into_iter().find(|(id, _)| *id == target_id) {
            if matches!(act, KeybindingsEditorAction::CopyCommandId(_)) {
                ui.copy_text(row.command.0);
            }
            action = act;
        }
    }

    RowOutcome {
        select,
        hovered: resp.hovered(),
        action,
    }
}

fn copied_binding(row: &KeybindingRow) -> String {
    #[derive(serde::Serialize)]
    struct Binding<'a> {
        key: &'a str,
        command: &'a str,
        #[serde(skip_serializing_if = "str::is_empty")]
        when: &'a str,
    }
    serde_json::to_string_pretty(&Binding {
        key: &row.key_spec, command: row.command.0, when: &row.raw_when,
    }).expect("string fields serialize to JSON")
}
