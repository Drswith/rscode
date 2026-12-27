//! Per-repository collapsible SCM section and file status row rendering (`DRS-330`, `DRS-350`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/scm/browser/scmViewPane.ts`.

use std::collections::HashMap;

use cpui::{Color, CursorIcon, Key, Style, Ui};
use rscode_syntax::LanguageId;
use rscode_theme::{Rgba8, VsCodeIconTheme};
use rscode_workspace::{GitFileStatus, KeychordMachine, RootId, ScmFileEntry, WhenContext};

use super::ScmAction;
use super::providers::ScmRepoEntry;
use crate::extensions::ExtensionsState;
use crate::menus::ScmRowContextAction;
use crate::menus::builders::render_scm_row_menu;
use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_repo_section(
    ui: &mut Ui<'_>,
    entry: &mut ScmRepoEntry,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    accent_bg: Color,
    list_colors: crate::focus_zone::ListFocusColors,
    focused_row_key: &mut Option<u64>,
    is_dark: bool,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> (ScmAction, bool) {
    let mut act = ScmAction::None;
    let mut focused = false;
    let root_id = entry.root_id;

    ui.key(600_000 + root_id.0, |ui| {
        ui.column().w_fill().gap(3).children(|ui| {
            // Collapsible repo header with branch + refresh.
            let (_, hdr_r) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .h(22)
                        .px(4)
                        .gap(4)
                        .items_center()
                        .justify_between(),
                )
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    ui.row().gap(4).items_center().overflow_hidden().children(|ui| {
                        render_codicon(
                            ui,
                            icons,
                            font_kinds,
                            if entry.expanded { "chevron-down" } else { "chevron-right" },
                            if entry.expanded { "▾" } else { "▸" },
                            12.0,
                            muted,
                        );
                        ui.text(entry.display_name.as_str())
                            .text_size(11)
                            .font_semibold()
                            .truncate()
                            .text_color(fg);
                        ui.text(entry.branch_label.as_str())
                            .text_size(10)
                            .truncate()
                            .text_color(muted);
                    });
                    let (_, refresh_r) = ui
                        .container(Style::row().size(20, 18).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "refresh", "↻", 12.0, fg);
                        });
                    if refresh_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if refresh_r.clicked() {
                        act = ScmAction::RefreshRepo(root_id);
                    }
                });
            if hdr_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if hdr_r.clicked() && act == ScmAction::None {
                entry.expanded = !entry.expanded;
            }

            if !entry.expanded {
                return;
            }

            // Per-repo commit message box + button (`4px` parent + `8px` = `12px` margin).
            ui.column().w_fill().px(8).gap(4).children(|ui| {
                let msg_resp = crate::vsc_ui::VscTextInput::show(
                    ui,
                    &mut entry.commit_message,
                    "Message (Cmd+Enter to commit)",
                    0.0,
                    false,
                )
                .response;
                if msg_resp.focused() {
                    focused = true;
                    if ui.input().command && ui.take_key(Key::Enter) {
                        act = ScmAction::CommitRepo(root_id);
                    }
                }

                let (_, commit_btn) = ui
                    .container(Style::row().w_fill().h(22).rounded(3).bg(accent_bg).center().gap(4))
                    .hover(|s| s.bg(accent_bg.alpha(0.85)))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "check", "✓", 12.0, Color::hex(0xFFFFFF));
                        ui.text("Commit").text_size(11).font_semibold().text_color(Color::hex(0xFFFFFF));
                    });
                if commit_btn.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if commit_btn.clicked() {
                    act = ScmAction::CommitRepo(root_id);
                }
            });

            let Some(snap) = &entry.snapshot else {
                return;
            };

            if !snap.staged.is_empty() {
                ui.row().w_fill().h(20).px(4).items_center().justify_between().children(|ui| {
                    ui.text(entry.staged_header.as_str()).text_size(10).font_semibold().text_color(muted);
                    let (_, r) = ui
                        .container(Style::row().size(18, 16).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "remove", "-", 11.0, fg);
                        });
                    if r.clicked() {
                        act = ScmAction::UnstageAllRepo(root_id);
                    }
                });
                for (idx, file) in snap.staged.iter().enumerate() {
                    let row_act = map_row_action_to_repo(
                        root_id,
                        render_scm_file_row(
                            ui,
                            (root_id.0 << 16) + 10_000 + idx as u64,
                            file,
                            true,
                            false,
                            fg,
                            muted,
                            hover_bg,
                            list_colors,
                            focused_row_key,
                            is_dark,
                            icons,
                            icon_bitmaps,
                            font_kinds,
                            keymap,
                            when_ctx,
                            extensions,
                            nls,
                        ),
                    );
                    if row_act != ScmAction::None {
                        act = row_act;
                    }
                }
            }

            ui.row().w_fill().h(20).px(4).items_center().justify_between().children(|ui| {
                ui.text(entry.changes_header.as_str()).text_size(10).font_semibold().text_color(muted);
                if !snap.working_tree.is_empty() {
                    let (_, r) = ui
                        .container(Style::row().size(18, 16).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "add", "+", 11.0, fg);
                        });
                    if r.clicked() {
                        act = ScmAction::StageAllRepo(root_id);
                    }
                }
            });
            for (idx, file) in snap.working_tree.iter().enumerate() {
                let row_act = map_row_action_to_repo(
                    root_id,
                    render_scm_file_row(
                        ui,
                        (root_id.0 << 16) + 20_000 + idx as u64,
                        file,
                        false,
                        false,
                        fg,
                        muted,
                        hover_bg,
                        list_colors,
                        focused_row_key,
                        is_dark,
                        icons,
                        icon_bitmaps,
                        font_kinds,
                        keymap,
                        when_ctx,
                        extensions,
                        nls,
                    ),
                );
                if row_act != ScmAction::None {
                    act = row_act;
                }
            }
        });
    });

    (act, focused)
}

fn map_row_action_to_repo(root_id: RootId, act: ScmAction) -> ScmAction {
    match act {
        ScmAction::StageFile(rel_path) => ScmAction::StageFileRepo { root_id, rel_path },
        ScmAction::UnstageFile(rel_path) => ScmAction::UnstageFileRepo { root_id, rel_path },
        ScmAction::OpenDiff { rel_path, staged } => ScmAction::OpenDiffRepo {
            root_id,
            rel_path,
            staged,
        },
        ScmAction::OpenFile(rel_path) => ScmAction::OpenFileRepo { root_id, rel_path },
        other => other,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_scm_file_row(
    ui: &mut Ui<'_>,
    key_id: u64,
    entry: &ScmFileEntry,
    staged: bool,
    view_as_tree: bool,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    list_colors: crate::focus_zone::ListFocusColors,
    focused_row_key: &mut Option<u64>,
    is_dark: bool,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ScmAction {
    let mut act = ScmAction::None;
    let file_name = entry
        .rel_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let parent_dir = entry
        .rel_path
        .parent()
        .and_then(|p| p.to_str())
        .filter(|s| !s.is_empty());
    let depth = if view_as_tree {
        entry.rel_path.components().count().saturating_sub(1)
    } else {
        0
    };
    let indent_left = 8.0 + (depth as f32) * 10.0;
    let (badge, badge_color) = scm_status_badge(entry.status, is_dark);
    let lang = LanguageId::from_path(&entry.rel_path);
    let file_icon = file_icon_for_path(icons, &entry.rel_path, lang);
    let is_focused = *focused_row_key == Some(key_id);
    let row_visual = crate::focus_zone::row_visual_state(
        crate::focus_zone::FocusZone::Scm,
        is_focused,
        is_focused,
        crate::focus_zone::ContextMenuTarget::ScmRow(key_id),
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

    let (_, row_resp) = ui.key(key_id, |ui| {
        ui.container(
            Style::row()
                .w_fill()
                .h(22)
                .pl(indent_left)
                .pr(4)
                .gap(4)
                .rounded(list_colors.row_radius)
                .border(1, row_border)
                .items_center()
                .justify_between()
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
            ui.container(Style::row().w_fill().gap(5).items_center().overflow_hidden())
                .children(|ui| {
                    render_resolved_icon(ui, file_icon, font_kinds, icon_bitmaps, 14.0);
                    ui.text(file_name)
                        .text_sm()
                        .truncate()
                        .text_color(fg);
                    if !view_as_tree
                        && let Some(dir) = parent_dir
                    {
                        ui.text(dir)
                            .text_size(11)
                            .truncate()
                            .w_fill()
                            .text_color(muted);
                    }
                });

            ui.row().gap(2).items_center().children(|ui| {
                let (_, open_r) = ui
                    .container(Style::row().size(18, 18).rounded(3).center())
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "go-to-file", "↗", 13.0, fg);
                    });
                if open_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if open_r.clicked() {
                    act = ScmAction::OpenFile(entry.rel_path.clone());
                }

                if staged {
                    let (_, unstage_r) = ui
                        .container(Style::row().size(18, 18).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "remove", "-", 12.0, fg);
                        });
                    if unstage_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if unstage_r.clicked() {
                        act = ScmAction::UnstageFile(entry.rel_path.clone());
                    }
                } else {
                    let (_, discard_r) = ui
                        .container(Style::row().size(18, 18).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "discard", "↺", 12.0, muted);
                        });
                    if discard_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if discard_r.clicked() {
                        act = ScmAction::RequestDiscard(entry.rel_path.clone());
                    }

                    let (_, stage_r) = ui
                        .container(Style::row().size(18, 18).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "add", "+", 12.0, fg);
                        });
                    if stage_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if stage_r.clicked() {
                        act = ScmAction::StageFile(entry.rel_path.clone());
                    }
                }

                ui.container(Style::row().w(14).center()).children(|ui| {
                    ui.text(badge)
                        .text_size(11)
                        .font_semibold()
                        .text_color(badge_color);
                });
            });
        })
    });

    if row_resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if row_resp.secondary_clicked() {
        *focused_row_key = Some(key_id);
        crate::focus_zone::lock_context_menu_target(
            crate::focus_zone::FocusZone::Scm,
            crate::focus_zone::ContextMenuTarget::ScmRow(key_id),
        );
    }
    if row_resp.clicked() && act == ScmAction::None {
        *focused_row_key = Some(key_id);
        crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Scm);
        act = ScmAction::OpenDiff {
            rel_path: entry.rel_path.clone(),
            staged,
        };
    }
    match render_scm_row_menu(ui, &row_resp, staged, keymap, when_ctx, extensions, nls) {
        ScmRowContextAction::None => {}
        ScmRowContextAction::OpenChanges => {
            act = ScmAction::OpenDiff {
                rel_path: entry.rel_path.clone(),
                staged,
            };
        }
        ScmRowContextAction::OpenFile => act = ScmAction::OpenFile(entry.rel_path.clone()),
        ScmRowContextAction::Stage => act = ScmAction::StageFile(entry.rel_path.clone()),
        ScmRowContextAction::Unstage => act = ScmAction::UnstageFile(entry.rel_path.clone()),
        ScmRowContextAction::Discard => act = ScmAction::RequestDiscard(entry.rel_path.clone()),
        ScmRowContextAction::ExtensionCommand(cmd) => act = ScmAction::ExtensionCommand(cmd),
    }

    act
}

pub(super) fn scm_status_badge(status: GitFileStatus, is_dark: bool) -> (&'static str, Color) {
    match status {
        GitFileStatus::Modified => (
            "M",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0xE2C08D)
            } else {
                Rgba8::rgb(0x895503)
            }),
        ),
        GitFileStatus::Added => (
            "A",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0x81B88B)
            } else {
                Rgba8::rgb(0x587C0C)
            }),
        ),
        GitFileStatus::Deleted => (
            "D",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0xC74E39)
            } else {
                Rgba8::rgb(0xAD0707)
            }),
        ),
        GitFileStatus::Untracked => (
            "U",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0x73C991)
            } else {
                Rgba8::rgb(0x007100)
            }),
        ),
        GitFileStatus::Renamed => (
            "R",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0x73C991)
            } else {
                Rgba8::rgb(0x007100)
            }),
        ),
        GitFileStatus::Conflicted => (
            "!",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0xE4676B)
            } else {
                Rgba8::rgb(0xAD0707)
            }),
        ),
        GitFileStatus::Clean | GitFileStatus::Ignored => ("", to_cpui_color(Rgba8::rgb(0x888888))),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_group_header(
    ui: &mut Ui<'_>,
    label: &str,
    count_str: &str,
    expanded: bool,
    is_staged: bool,
    show_bulk_action: bool,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> (bool, ScmAction) {
    let mut act = ScmAction::None;
    let hdr_key = if is_staged { 0x5100_0001_u64 } else { 0x5100_0002_u64 };
    let prev_hovered = ui.local_mut(hdr_key, || false, |v| *v);
    let (_, hdr_resp) = ui
        .container(
            Style::row()
                .w_fill()
                .h(22)
                .pl(4)
                .pr(12)
                .pt(2)
                .gap(4)
                .items_center()
                .justify_between(),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.row().gap(4).items_center().children(|ui| {
                render_codicon(
                    ui,
                    icons,
                    font_kinds,
                    if expanded { "chevron-down" } else { "chevron-right" },
                    if expanded { "▾" } else { "▸" },
                    12.0,
                    muted,
                );
                ui.text(label).text_size(13).text_color(fg);
            });
            ui.row().gap(4).items_center().children(|ui| {
                if show_bulk_action && prev_hovered {
                    let (icon, fallback, tip, cmd, emit) = if is_staged {
                        ("remove", "-", "Unstage All Changes", rscode_workspace::CommandId::GIT_UNSTAGE_ALL, ScmAction::UnstageAll)
                    } else {
                        ("add", "+", "Stage All Changes", rscode_workspace::CommandId::GIT_STAGE_ALL, ScmAction::StageAll)
                    };
                    let (_, btn) = ui
                        .container(Style::row().size(20, 18).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, icon, fallback, 13.0, fg);
                        });
                    if btn.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    crate::tooltip::workbench_tooltip(ui, &btn, tip, Some(cmd), cpui::Side::Bottom, keymap, when_ctx);
                    if btn.clicked() {
                        act = emit;
                    }
                }
                let pal = crate::vsc_ui::VscPalette::current();
                ui.container(
                    Style::row()
                        .min_w(if pal.modern_ui { 19 } else { 18 })
                        .h(if pal.modern_ui { 19 } else { 18 })
                        .px(6)
                        .rounded(if pal.modern_ui { 9.5 } else { 9.0 })
                        .bg(pal.badge_bg)
                        .center(),
                )
                .children(|ui| {
                    ui.text(count_str)
                        .text_size(11)
                        .font_semibold()
                        .text_color(pal.badge_fg);
                });
            });
        });
    let now_hovered = hdr_resp.hovered();
    if now_hovered != prev_hovered {
        ui.local_mut(hdr_key, || now_hovered, |v| *v = now_hovered);
        ui.request_repaint();
    }
    if hdr_resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    let toggled = hdr_resp.clicked() && act == ScmAction::None;
    (toggled, act)
}
