//! Per-repository collapsible SCM section and file status row rendering (`DRS-330`, `DRS-350`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/scm/browser/scmViewPane.ts`.

use crate::explorer::row::ROW_HEIGHT;
use std::collections::HashMap;

use cpui::{Color, CursorIcon, Key, Style, Ui};
use rscode_syntax::LanguageId;
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{KeychordMachine, RootId, ScmFileEntry, WhenContext};

use super::ScmAction;
use super::providers::ScmRepoEntry;
use crate::explorer::row::RowInteraction;
use crate::extensions::ExtensionsState;
use crate::menus::MenuId;
use crate::menus::ScmRowContextAction;
use crate::menus::builders::rows::render_scm_resource_menu;
use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon,
    transparent,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_repo_section(
    ui: &mut Ui<'_>,
    entry: &mut ScmRepoEntry,
    always_show_actions: bool,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    list_colors: crate::focus_zone::ListFocusColors,
    focused_row_key: &mut Option<u64>,
    theme: &ThemePackage,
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
                        .h(ROW_HEIGHT)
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
                    crate::vsc_ui::action::bind(ui, &refresh_r, "git.refresh", "Refresh");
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

                let pal = crate::vsc_ui::VscPalette::current();
                let (_, commit_btn) = ui
                    .container(Style::row().w_fill().h(crate::vsc_ui::VscButton::HEIGHT)
                        .rounded(crate::vsc_ui::CORNER_RADIUS_SMALL).bg(pal.btn_bg).center().gap(4))
                    .hover(|s| s.bg(pal.btn_hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "check", "✓", 16.0, pal.btn_fg);
                        ui.text("Commit").text_size(13).font_medium().text_color(pal.btn_fg);
                    });
                crate::vsc_ui::action::bind(ui, &commit_btn, "git.commit", "Commit");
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
                    crate::vsc_ui::action::bind(ui, &r, "git.unstageAll", "Unstage All Changes");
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
                            always_show_actions,
                            fg,
                            muted,
                            hover_bg,
                            list_colors,
                            focused_row_key,
                            theme,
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
                    crate::vsc_ui::action::bind(ui, &r, "git.stageAll", "Stage All Changes");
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
                        true,
                        false,
                        always_show_actions,
                        fg,
                        muted,
                        hover_bg,
                        list_colors,
                        focused_row_key,
                        theme,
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
    multi_root: bool,
    view_as_tree: bool,
    always_show_actions: bool,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    list_colors: crate::focus_zone::ListFocusColors,
    focused_row_key: &mut Option<u64>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ScmAction {
    let mut act = ScmAction::None;
    let staged = entry.staged;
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
    let modern = crate::vsc_ui::VscPalette::current().modern_ui;
    // tree.css twistie spacer, scm.css trailing column and Modern padding.css.
    let indent_left = 18.0 + (depth as f32) * 8.0;
    let (badge, badge_color) = crate::explorer::tree::git_status_badge(entry.status, theme)
        .unwrap_or(("", muted));
    let lang = LanguageId::from_path(&entry.rel_path);
    let file_icon = file_icon_for_path(icons, &entry.rel_path, lang);
    let is_focused = *focused_row_key == Some(key_id);
    // listWidget.ts and iconlabel.css inherit the focused row's text color.
    let icon_fg = if is_focused { fg } else { crate::to_cpui_color(theme.colors.icon_fg) };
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

    let mut hit = RowInteraction::default();
    let show_actions = RowInteraction::reveal(ui, key_id, is_focused || always_show_actions);
    let (_, row_resp) = ui.key((key_id, &entry.rel_path), |ui| {
        ui.container(
            Style::row()
                .w_fill()
                .h(ROW_HEIGHT)
                .pl(indent_left)
                .pr(super::tree_content_inset() + 3)
                .gap(4)
                .rounded(list_colors.row_radius)
                .border(if row_border.a > 0.0 { 1 } else { 0 }, row_border)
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
            ui.container(Style::row().w_fill().gap(0).items_center().overflow_hidden())
                .children(|ui| {
                    render_resolved_icon(ui, file_icon, font_kinds, icon_bitmaps, 18.0);
                    let name_font = crate::vsc_ui::system_font::system_font();
                    let name_w = ui.font_system().measure(name_font, file_name);
                    ui.text(file_name)
                        .w(name_w.ceil())
                        .font(name_font.kind)
                        .letter_spacing(name_font.letter_spacing)
                        .text_size(name_font.size)
                        .truncate()
                        .text_color(fg);
                    if !view_as_tree
                        && let Some(dir) = parent_dir
                    {
                        // iconlabel.css: description margin is half its 0.9em font size.
                        ui.container(Style::row().w(13.0 * 0.9 * 0.5));
                        ui.text(dir)
                            .mt(1)
                            .text_size(12)
                            .truncate()
                            .w_fill()
                            .text_color(if is_focused { fg } else { muted });
                    }
                });

            ui.row().gap(if modern { 2 } else { 0 }).items_center().children(|ui| {
                if show_actions {
                    let open = ("git.openFile", "Open File", "go-to-file", "↗");
                    let command = if staged {
                        hit.toolbar(ui, "scm.index.row", [
                            open, ("git.unstage", "Unstage Changes", "remove", "-"),
                        ], icons, font_kinds, icon_fg)
                    } else if multi_root {
                        hit.toolbar(ui, "scm.workingTree.row", [
                            open, ("git.stage", "Stage Changes", "add", "+"),
                        ], icons, font_kinds, icon_fg)
                    } else {
                        hit.toolbar(ui, "scm.workingTree.row", [
                            open,
                            ("git.clean", "Discard Changes", "discard", "↺"),
                            ("git.stage", "Stage Changes", "add", "+"),
                        ], icons, font_kinds, icon_fg)
                    };
                    if let Some(command) = command {
                        let path = entry.rel_path.clone();
                        act = match command {
                            "git.openFile" => ScmAction::OpenFile(path),
                            "git.unstage" => ScmAction::UnstageFile(path),
                            "git.clean" => ScmAction::RequestDiscard(path),
                            "git.stage" => ScmAction::StageFile(path),
                            _ => ScmAction::None,
                        };
                    }
                }

                // iconlabel.css: 5px before the decoration, including the action gap.
                let margin = if modern { 3 } else { 5 };
                ui.container(Style::row().pl(margin).w(16 + margin).center()).children(|ui| {
                    ui.text(badge)
                        .text_size(11)
                        .font_semibold()
                        .text_color(badge_color.alpha(badge_color.a * 0.75));
                });
            });
        })
    });

    hit.track(ui, key_id, &row_resp);
    if hit.row_hovered(&row_resp)
        && crate::vsc_ui::VscHoverTooltip::over_tree_label(ui, &row_resp, indent_left)
    {
        crate::vsc_ui::VscHoverTooltip::show_explorer_row(ui, &row_resp, entry.rel_path.display());
    }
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
    match render_scm_resource_menu(ui, &row_resp, staged, Some(entry), multi_root, keymap, when_ctx, extensions, nls) {
        ScmRowContextAction::None => {}
        ScmRowContextAction::OpenChanges => {
            act = ScmAction::OpenDiff {
                rel_path: entry.rel_path.clone(),
                staged,
            };
        }
        ScmRowContextAction::OpenHead => act = ScmAction::OpenHead(entry.old_path.as_ref().unwrap_or(&entry.rel_path).clone()),
        ScmRowContextAction::Ignore => act = ScmAction::Ignore(entry.rel_path.clone()),
        ScmRowContextAction::RevealInExplorer => act = ScmAction::RevealInExplorer(entry.rel_path.clone()),
        ScmRowContextAction::RevealInFinder => act = ScmAction::RevealInFinder(entry.rel_path.clone()),
        ScmRowContextAction::OpenFile => act = ScmAction::OpenFile(entry.rel_path.clone()),
        ScmRowContextAction::Stage => act = ScmAction::StageFile(entry.rel_path.clone()),
        ScmRowContextAction::Unstage => act = ScmAction::UnstageFile(entry.rel_path.clone()),
        ScmRowContextAction::Discard => act = ScmAction::RequestDiscard(entry.rel_path.clone()),
        ScmRowContextAction::ExtensionCommand(cmd) => act = ScmAction::ExtensionCommand(cmd),
    }

    act
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_group_header(
    ui: &mut Ui<'_>,
    label: &str,
    count_str: &str,
    expanded: bool,
    is_staged: bool,
    show_bulk_action: bool,
    view_as_tree: bool,
    fg: Color,
    icon_fg: Color,
    hover_bg: Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> (bool, ScmAction) {
    let pal = crate::vsc_ui::VscPalette::current();
    let mut act = ScmAction::None;
    let hdr_key = if is_staged { 0x5100_0001_u64 } else { 0x5100_0002_u64 };
    let mut hit = RowInteraction::default();
    let prev_hovered = RowInteraction::reveal(ui, hdr_key, false);
    let (_, hdr_resp) = ui
        .container(
            Style::row()
                .w_fill()
                .h(ROW_HEIGHT)
                .pl(if pal.modern_ui { 10 } else { 11 })
                .pr(if pal.modern_ui { 7 } else { 15 })
                .gap(4)
                .items_center()
                .justify_between(),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            // abstractTree.ts:353,499 and tree.css:45-54. Translate the
            // twistie 3px within its 6px trailing padding, keeping the label at 30px.
            ui.row().gap(if pal.modern_ui { 4 } else { 3 }).items_center().children(|ui| {
                render_codicon(
                    ui,
                    icons,
                    font_kinds,
                    if expanded { "chevron-down" } else { "chevron-right" },
                    if expanded { "▾" } else { "▸" },
                    16.0,
                    icon_fg,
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
                    let toolbar = crate::vsc_ui::action::Toolbar::new(ui, "scm.group", [cmd.0])
                        .with_titles([tip]);
                    let (_, btn) = ui
                        .container(Style::row().size(20, 20).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, icon, fallback, 16.0, icon_fg);
                        });
                    if btn.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    crate::tooltip::workbench_tooltip(ui, &btn, tip, Some(cmd), cpui::Side::Bottom, keymap, when_ctx);
                    hit.action(ui, &btn, "");
                    if toolbar.attach(ui, &btn, 0) {
                        act = emit;
                    }
                }
                ui.container(
                    Style::row()
                        .min_w(if pal.modern_ui { 19 } else { 16 }) // scm.css:316, one tabular digit
                        .h(if pal.modern_ui { 19 } else { 18 })
                        .px(if pal.modern_ui { 6 } else { 5 })
                        .rounded(if pal.modern_ui { 9.5 } else { 9.0 })
                        .bg(pal.badge_bg)
                        .center(),
                )
                .children(|ui| {
                    if pal.modern_ui {
                        // scm.css: tabular-nums reserves one zero advance per digit.
                        let font = cpui::Font::ui(10.0);
                        let digit = ui.font_system().measure(font, "0");
                        let width = ui.font_system().measure(font, count_str);
                        ui.container(Style::row().w(digit * count_str.len() as f32).center()).children(|ui| {
                            ui.text(count_str).w(width).line_height(11).text_size(10)
                                .font_semibold().text_color(pal.badge_fg);
                        });
                    } else {
                        ui.text(count_str).line_height(11).text_size(11).text_color(pal.badge_fg);
                    }
                });
            });
        });
    hit.track(ui, hdr_key, &hdr_resp);
    let mut routes = Vec::new();
    let chosen = crate::vsc_ui::vsc_context_menu(ui, &hdr_resp, |menu| {
        let mut env = crate::menus::MenuWhenEnv::for_context_menu().with_view("workbench.scm").for_scm_row(is_staged);
        env.scm_tree = view_as_tree;
        crate::menus::builders::contributions::append_declared_commands(
            menu, MenuId::ScmResourceGroupContext, &env,
            |command| super::actions::git_action(command)
                .map(|(action, enabled)| (action, enabled && show_bulk_action)),
            &mut routes,
        );
    });
    if let Some((_, action)) = routes.into_iter().find(|(id, _)| Some(*id) == chosen) {
        act = action;
    }
    if hdr_resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    let toggled = hdr_resp.clicked() && act == ScmAction::None;
    (toggled, act)
}
