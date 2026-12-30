//! Pure-CPU rendering for the enhanced nested `Outline` tree, toolbar, and `Preview` sidebar.

use std::collections::HashMap;

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme, WorkbenchColors};
use rscode_workspace::{KeychordMachine, WhenContext};

use super::sort::OutlineSortMode;
use super::tree::{OutlineDisplayRow, find_follow_cursor_row};
use super::{OutlineViewAction, OutlineViewState};
use crate::editor_groups::EditorGroup;
use crate::preview::markdown::render_markdown_preview;
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::{VscInputBox, vsc_dropdown_menu};
use crate::{WorkbenchApp, WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

const OUTLINE_ROW_HEIGHT: f32 = 22.0;

fn format_line_badge(line_1: u32, buf: &mut [u8; 16]) -> &str {
    buf[0] = b':';
    let mut n = line_1;
    let mut rev = [0u8; 15];
    let mut len = 0_usize;
    if n == 0 {
        rev[0] = b'0';
        len = 1;
    } else {
        while n > 0 && len < rev.len() {
            rev[len] = b'0' + (n % 10) as u8;
            n /= 10;
            len += 1;
        }
    }
    for i in 0..len {
        buf[1 + i] = rev[len - 1 - i];
    }
    std::str::from_utf8(&buf[..=len]).unwrap_or(":0")
}

/// Renders the 3 standard Outline header toolbar actions:
/// `Follow Cursor`, `Filter on Type`, and `Sort By` (`Position` | `Name` | `Category`).
pub fn render_outline_toolbar(
    ui: &mut Ui<'_>,
    state: &mut OutlineViewState,
    colors: &WorkbenchColors,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) {
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let active_fg = to_cpui_color(colors.activity_bar_active_border);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let active_bg = to_cpui_color(colors.list_active_selection_bg);

    // 1. Follow Cursor toggle
    let follow_fg = if state.follow_cursor { active_fg } else { muted };
    let follow_bg = if state.follow_cursor {
        active_bg
    } else {
        transparent()
    };
    let (_, follow_resp) = ui
        .container(
            Style::row()
                .size(18, 18)
                .rounded(3)
                .bg(follow_bg)
                .center(),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            render_codicon(ui, icons, font_kinds, "target", "◎", 12.0, follow_fg);
        });
    crate::vsc_ui::action::context(ui, &follow_resp, "outline.followCursor");
    if follow_resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    workbench_tooltip(
        ui,
        &follow_resp,
        "Follow Cursor",
        None,
        Side::Bottom,
        keymap,
        when_ctx,
    );
    if follow_resp.clicked() {
        state.follow_cursor = !state.follow_cursor;
    }

    // 2. Filter on Type toggle
    let filter_on = state.filter_visible || !state.filter_query.is_empty();
    let filter_fg = if filter_on { active_fg } else { muted };
    let filter_bg = if filter_on { active_bg } else { transparent() };
    let (_, filter_resp) = ui
        .container(
            Style::row()
                .size(18, 18)
                .rounded(3)
                .bg(filter_bg)
                .center(),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            render_codicon(ui, icons, font_kinds, "filter", "⏷", 12.0, filter_fg);
        });
    crate::vsc_ui::action::context(ui, &filter_resp, "outline.filterOnType");
    if filter_resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    workbench_tooltip(
        ui,
        &filter_resp,
        "Filter on Type",
        None,
        Side::Bottom,
        keymap,
        when_ctx,
    );
    if filter_resp.clicked() {
        state.filter_visible = !state.filter_visible;
        if !state.filter_visible && !state.filter_query.is_empty() {
            state.filter_query.clear();
            state.bump_filter_rev();
        }
    }

    // 3. Sort By dropdown (`Position` | `Name` | `Category`)
    let (_, sort_resp) = ui
        .container(Style::row().size(18, 18).rounded(3).center())
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 13.0, muted);
        });
    if sort_resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    workbench_tooltip(
        ui,
        &sort_resp,
        "Sort By...",
        None,
        Side::Bottom,
        keymap,
        when_ctx,
    );
    let mut sort_routes = [(0_usize, OutlineSortMode::Position); 3];
    let current_sort = state.sort_mode;
    let chosen = vsc_dropdown_menu(ui, &sort_resp, |menu| {
        for (i, mode) in [
            OutlineSortMode::Position,
            OutlineSortMode::Name,
            OutlineSortMode::Category,
        ]
        .into_iter()
        .enumerate()
        {
            let id = menu.item(mode.label()).checked(current_sort == mode).id();
            sort_routes[i] = (id, mode);
        }
    });
    if let Some(target_id) = chosen {
        for (id, mode) in sort_routes {
            if id == target_id {
                state.set_sort_mode(mode);
                break;
            }
        }
    }
}

/// Renders the body of the nested `Outline` view (optional inline filter box + symbol tree).
#[allow(clippy::too_many_arguments)]
pub fn render_outline_rows(
    ui: &mut Ui<'_>,
    rows: &[OutlineDisplayRow],
    active_title: &str,
    cursor_line_1: u32,
    follow_cursor: bool,
    filter_visible: bool,
    focus_filter: bool,
    filter_query: &mut String,
    colors: &WorkbenchColors,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    scroll_target_row: &mut Option<usize>,
) -> (OutlineViewAction, bool) {
    let fg = to_cpui_color(colors.side_bar_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let sel_bg = to_cpui_color(colors.list_active_selection_bg);

    let mut action = OutlineViewAction::None;
    let mut filter_changed = false;

    ui.container(Style::column().fill().overflow_hidden())
        .children(|ui| {
            if filter_visible {
                let before_len = filter_query.len();
                let mut hash_before = 0_u64;
                for b in filter_query.bytes() {
                    hash_before = hash_before.wrapping_mul(31).wrapping_add(u64::from(b));
                }
                ui.container(Style::row().w_fill().px(6).py(4)).children(|ui| {
                    use crate::focus_zone::{self, FocusZone};
                    let input = VscInputBox::show(ui, filter_query, "Filter symbols...", 180.0, false);
                    if input.clicked() {
                        focus_zone::claim_zone(FocusZone::Outline);
                    }
                    if focus_filter {
                        ui.focus(&input);
                    } else if input.focused() && ui.take_key(cpui::Key::Enter) {
                        ui.clear_focus();
                    }
                });
                let mut hash_after = 0_u64;
                for b in filter_query.bytes() {
                    hash_after = hash_after.wrapping_mul(31).wrapping_add(u64::from(b));
                }
                if filter_query.len() != before_len || hash_after != hash_before {
                    filter_changed = true;
                }
            }

            if rows.is_empty() {
                *scroll_target_row = None;
                ui.container(Style::column().fill().p(12).gap(4)).children(|ui| {
                    ui.text(active_title)
                        .text_sm()
                        .font_semibold()
                        .text_color(fg);
                    ui.text("No symbols found in the active document.")
                        .text_sm()
                        .text_color(muted);
                });
                return;
            }

            let active_row_idx = if follow_cursor {
                find_follow_cursor_row(rows, cursor_line_1)
            } else {
                None
            };
            *scroll_target_row = active_row_idx;

            let row_radius = if crate::vsc_ui::VscPalette::current().modern_ui {
                4.0
            } else {
                0.0
            };

            let (_, scroll) = crate::vsc_ui::VscScrollArea::new().fill().children_with_response(ui, |ui| {
                ui.container(Style::column().w_fill().px(4).py(2)).children(|ui| {
                    let mut badge_buf = [0u8; 16];
                    for (idx, row) in rows.iter().enumerate() {
                        let is_active = active_row_idx == Some(idx);
                        let row_bg = if is_active { sel_bg } else { transparent() };
                        let indent = 4.0 + f32::from(row.depth) * 12.0;
                        let badge = format_line_badge(row.start_line, &mut badge_buf);

                        let mut toggle_clicked = false;
                        let (_, resp) = ui.key(row.id, |ui| {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(OUTLINE_ROW_HEIGHT)
                                    .pl(indent)
                                    .pr(4)
                                    .gap(4)
                                    .rounded(row_radius)
                                    .items_center()
                                    .justify_between()
                                    .overflow_hidden()
                                    .bg(row_bg),
                            )
                            .hover(|s| if is_active { s } else { s.bg(hover_bg) })
                            .children_with_response(|ui| {
                                ui.row()
                                    .gap(4)
                                    .items_center()
                                    .children(|ui| {
                                        if row.has_children {
                                            let chev = if row.is_expanded {
                                                "chevron-down"
                                            } else {
                                                "chevron-right"
                                            };
                                            let (_, chev_r) = ui
                                                .container(Style::row().size(14, 14).center())
                                                .children_with_response(|ui| {
                                                    render_codicon(
                                                        ui,
                                                        icons,
                                                        font_kinds,
                                                        chev,
                                                        if row.is_expanded { "▾" } else { "▸" },
                                                        11.0,
                                                        muted,
                                                    );
                                                });
                                            if chev_r.clicked() {
                                                toggle_clicked = true;
                                            }
                                        } else {
                                            ui.container(Style::row().size(14, 14))
                                                .children(|_| {});
                                        }
                                        render_codicon(
                                            ui,
                                            icons,
                                            font_kinds,
                                            row.kind_codicon,
                                            "•",
                                            13.0,
                                            to_cpui_color(colors.symbol_icon_fg(row.kind_codicon)),
                                        );
                                        ui.text(row.name.as_str())
                                            .text_size(12)
                                            .truncate()
                                            .text_color(fg);
                                    });
                                ui.text(badge).text_size(11).text_color(muted);
                            })
                        });

                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if toggle_clicked {
                            action = OutlineViewAction::ToggleCollapse(row.id);
                        } else if resp.clicked() {
                            action = OutlineViewAction::JumpToLine(row.start_line);
                        }
                    }
                });
            });
            // outlinePane.ts:326–346 reveals an offscreen symbol once, leaving manual scroll alone.
            let height = scroll.rect().h;
            let target = active_row_idx.map(|i| (i, rows[i].id));
            if height > 0.
                && ui.local_mut(("outline-follow", scroll.id()), || None, |last| {
                    std::mem::replace(last, target) != target
                })
                && let Some(i) = active_row_idx
            {
                let top = 2. + i as f32 * OUTLINE_ROW_HEIGHT;
                let offset = ui.scroll_offset(&scroll);
                if top < offset || top + OUTLINE_ROW_HEIGHT > offset + height {
                    ui.set_scroll_offset(&scroll, (top + (OUTLINE_ROW_HEIGHT - height) * 0.5).max(0.));
                }
            }
        });

    (action, filter_changed)
}

#[test]
fn outline_reveals_changed_symbol_without_undoing_manual_scroll() {
    use cpui_test::{Harness, Role, Setup};
    use crate::ExplorerPaneId;

    let mut app = WorkbenchApp::default();
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let source: String = (1..=20).map(|i| format!("fn item_{i}() {{}}\n")).collect();
    app.open_memory_buffer("outline.rs".into(), &source, false);
    app.explorer_panes.set_expanded(ExplorerPaneId::Outline, true);
    let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts), app);
    h.settle();
    let body = h.app.explorer_panes.stack.body_rects[1];
    let visible = |h: &Harness<WorkbenchApp>, name: &str| {
        h.all(Role::Label).into_iter().any(|e| {
            e.name() == Some(name) && body.contains(e.center().0, e.center().1)
        })
    };
    assert!(!visible(&h, "item_10"));
    h.app.goto_line_in_active_tab(10, Some(1));
    h.frame();
    h.settle();
    assert!(visible(&h, "item_10"));
    h.scroll_at((body.x + 60., body.y + 50.), 0., 150.);
    h.settle();
    h.frame();
    assert!(!visible(&h, "item_10"));
    h.app.goto_line_in_active_tab(11, Some(1));
    h.frame();
    h.settle();
    assert!(visible(&h, "item_11"));
}

/// Renders the pure-CPU `Preview` view inside a sidebar slot.
pub(crate) fn render_preview_sidebar_view(
    app: &WorkbenchApp,
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) {
    let fg = to_cpui_color(app.colors.side_bar_fg);
    let muted = to_cpui_color(app.colors.tab_inactive_fg);

    let active_rel = app
        .editor_groups
        .active_group()
        .and_then(EditorGroup::active_tab_ref)
        .map(|t| t.rel_path.as_path());

    if let Some(rel) = active_rel
        && let Some(doc) = app.preview.markdown_doc(rel)
    {
        crate::vsc_ui::VscScrollArea::new().fill().px(8.0).py(6.0).children(ui, |ui| {
            let empty_images = HashMap::new();
            let _ = render_markdown_preview(ui, doc, &empty_images, None, theme);
        });
        return;
    }

    ui.container(Style::column().fill().p(12).gap(6)).children(|ui| {
        ui.row().gap(6).items_center().children(|ui| {
            render_codicon(ui, icons, font_kinds, "open-preview", "◫", 14.0, muted);
            ui.text("Preview")
                .text_sm()
                .font_semibold()
                .text_color(fg);
        });
        ui.text("Open a Markdown file to view its pure-CPU live preview here.")
            .text_sm()
            .text_color(muted);
    });
}
