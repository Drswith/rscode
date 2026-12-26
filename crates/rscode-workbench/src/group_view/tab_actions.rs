//! Editor group header action toolbar and `MenuId.EditorTitleContext` dropdown
//! extracted from `group_view/tabs.rs`.
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/browser/parts/editor/media/multieditortabscontrol.css`
//! - `src/vs/base/browser/ui/actionbar/actionbar.css`

use cpui::{CursorIcon, Rect, Side, Ui, Style};
use rscode_workspace::CommandId;

use super::tabs::TabPalette;
use super::{GroupEvents, GroupRenderCtx};
use crate::editor_groups::{EditorGroup, TabKind};
use crate::group_modal::render_group_more_menu;
use crate::keybindings_editor::KeybindingsEditorAction;
use crate::menus::TabContextAction;
use crate::settings_editor::{SettingsEditorAction, SettingsScopeTab};
use crate::tooltip::workbench_tooltip;
use crate::render_codicon;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_group_actions(
    ui: &mut Ui<'_>,
    group: &EditorGroup,
    is_connected: bool,
    row_h: f32,
    settings_scope_tab: SettingsScopeTab,
    pal: &TabPalette,
    ctx: &GroupRenderCtx<'_>,
    events: &mut GroupEvents,
    group_close_rects: &mut Vec<(u64, Rect)>,
    group_more_rects: &mut Vec<(u64, Rect)>,
) {
    let group_id = group.id;
    let active_kind = group.active_tab_ref().map(|t| t.kind);
    let action_fg = if is_connected {
        pal.inactive_fg
    } else {
        crate::to_cpui_color(ctx.theme.colors.editor_fg)
    };
    let container_style = if is_connected {
        Style::row().h(row_h).pr(5).gap(4).bg(pal.inactive_bg).items_center()
    } else {
        Style::row().h(35.0).pr(12).pt(2).gap(4).items_center()
    };
    ui.container(container_style).children(|ui| {
        ui.container(
            Style::row()
                .absolute()
                .left(0.0)
                .right(0.0)
                .bottom(0.0)
                .h(1.0)
                .bg(if is_connected {
                    pal.card_border
                } else {
                    pal.border
                }),
        );
        // Top-right `editor-actions` Open JSON buttons for Settings & Keyboard Shortcuts tabs
        // (`ADR-0009` Decision E / `DRS-351`).
        match active_kind {
            Some(TabKind::SettingsEditor) => {
                let (_, json_r) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(pal.toolbar_hover_bg))
                    .active(|s| s.bg(pal.toolbar_active_bg))
                    .children_with_response(|ui| {
                        render_codicon(
                            ui, ctx.icons, ctx.font_kinds, "go-to-file", "{}", 14.0, pal.inactive_fg,
                        );
                    });
                if json_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                workbench_tooltip(
                    ui,
                    &json_r,
                    "Open Settings (JSON)",
                    Some(CommandId::OPEN_SETTINGS_JSON),
                    Side::Bottom,
                    ctx.keymap,
                    ctx.when_ctx,
                );
                if json_r.clicked() {
                    events.settings_editor_action =
                        SettingsEditorAction::OpenSettingsJson(settings_scope_tab);
                }
            }
            Some(TabKind::KeybindingsEditor) => {
                let (_, json_r) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(pal.toolbar_hover_bg))
                    .active(|s| s.bg(pal.toolbar_active_bg))
                    .children_with_response(|ui| {
                        render_codicon(
                            ui, ctx.icons, ctx.font_kinds, "go-to-file", "{}", 14.0, pal.inactive_fg,
                        );
                    });
                if json_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                workbench_tooltip(
                    ui,
                    &json_r,
                    "Open Keyboard Shortcuts (JSON)",
                    Some(CommandId::OPEN_KEYBINDINGS_JSON),
                    Side::Bottom,
                    ctx.keymap,
                    ctx.when_ctx,
                );
                if json_r.clicked() {
                    events.keybindings_editor_action =
                        KeybindingsEditorAction::OpenKeybindingsJson;
                }
            }
            _ => {}
        }
        let (_, split_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(pal.toolbar_hover_bg))
            .active(|s| s.bg(pal.toolbar_active_bg))
            .children_with_response(|ui| {
                render_codicon(
                    ui, ctx.icons, ctx.font_kinds, "split-horizontal", "◫", 16.0, action_fg,
                );
            });
        if split_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        workbench_tooltip(
            ui, &split_r, "Split Editor Right", Some(CommandId::SPLIT_EDITOR),
            Side::Bottom, ctx.keymap, ctx.when_ctx,
        );
        if split_r.clicked() {
            events.split_group = Some(group_id);
        }

        if ctx.leaf_count > 1 {
            let (_, close_g_r) = ui
                .container(Style::row().size(22, 22).rounded(4).center())
                .hover(|s| s.bg(pal.toolbar_hover_bg))
                .active(|s| s.bg(pal.toolbar_active_bg))
                .children_with_response(|ui| {
                    render_codicon(
                        ui, ctx.icons, ctx.font_kinds, "close", "×", 14.0, pal.inactive_fg,
                    );
                });
            group_close_rects.push((group_id, close_g_r.rect()));
            if close_g_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            workbench_tooltip(
                ui, &close_g_r, "Close Group", Some(CommandId::CLOSE_EDITOR_GROUP),
                Side::Bottom, ctx.keymap, ctx.when_ctx,
            );
            if close_g_r.clicked() {
                events.close_group = Some(group_id);
            }
        }

        let more_fg = action_fg.alpha(0.85);
        let (_, more_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(pal.toolbar_hover_bg))
            .active(|s| s.bg(pal.toolbar_active_bg))
            .children_with_response(|ui| {
                render_codicon(
                    ui, ctx.icons, ctx.font_kinds, "ellipsis", "⋯", 16.0, more_fg,
                );
            });
        let more_rect = more_r.rect();
        group_more_rects.push((group_id, more_rect));
        if more_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        workbench_tooltip(
            ui, &more_r, "More Actions...", None, Side::Bottom, ctx.keymap, ctx.when_ctx,
        );
        if let Some(act) = render_editor_title_context_dropdown(
            ui,
            &more_r,
            group.active_tab_ref().is_some_and(|t| t.is_preview),
            ctx,
        ) {
            events.tab_context_action = Some((group_id, group.active_tab, act));
        }
        if ctx.leaf_count > 1 && ctx.group_more_menu_open == Some(group_id) {
            render_group_more_menu(ui, group_id, more_rect, ctx, events);
        }
    });
}

fn render_editor_title_context_dropdown(
    ui: &mut Ui<'_>,
    trigger: &cpui::Response,
    is_preview: bool,
    ctx: &GroupRenderCtx<'_>,
) -> Option<TabContextAction> {
    use crate::menus::loader::global_menu_registry;
    use crate::menus::registry::{MenuId, SubmenuId};
    use crate::menus::vsc_menu_item_for_cmd;
    use crate::menus::when_eval::MenuWhenEnv;
    use crate::nls::keys as nk;
    use crate::vsc_ui::vsc_dropdown_menu;

    let env = MenuWhenEnv::from_when_context(ctx.when_ctx).for_editor_tab(is_preview, false, false);
    let mut routes: Vec<(usize, TabContextAction)> = Vec::new();
    let t = |k| ctx.nls.lookup_plain(k);
    let chosen = vsc_dropdown_menu(ui, trigger, |menu| {
        let groups =
            global_menu_registry().eval_menu_grouped_with_env(MenuId::EditorTitleContext, &env);
        for (g_idx, group) in groups.iter().enumerate() {
            if g_idx > 0 {
                menu.separator();
            }
            for entry in group {
                if entry.submenu_id == Some(SubmenuId::EditorSplitMoveSubmenu) {
                    menu.submenu(entry.title_key.as_str(), |sub| {
                        let sub_groups = global_menu_registry()
                            .eval_menu_grouped_with_env(MenuId::EditorSplitMoveSubmenu, &env);
                        for (sg_idx, sg) in sub_groups.iter().enumerate() {
                            if sg_idx > 0 {
                                sub.separator();
                            }
                            for se in sg {
                                let mapped = match se.command_id.as_str() {
                                    "workbench.action.splitEditorUp" => Some((TabContextAction::SplitUp, None)),
                                    "workbench.action.splitEditorDown" => Some((TabContextAction::SplitDown, Some(CommandId::SPLIT_EDITOR_DOWN))),
                                    "workbench.action.splitEditorLeft" => Some((TabContextAction::SplitLeft, None)),
                                    "workbench.action.splitEditorRight" => Some((TabContextAction::SplitRight, Some(CommandId::SPLIT_EDITOR))),
                                    "workbench.action.moveEditorToAboveGroup" => Some((TabContextAction::MoveAbove, None)),
                                    "workbench.action.moveEditorToBelowGroup" => Some((TabContextAction::MoveBelow, None)),
                                    "workbench.action.moveEditorToLeftGroup" => Some((TabContextAction::MoveLeft, Some(CommandId::MOVE_EDITOR_LEFT_GROUP))),
                                    "workbench.action.moveEditorToRightGroup" => Some((TabContextAction::MoveRight, Some(CommandId::MOVE_EDITOR_RIGHT_GROUP))),
                                    "workbench.action.splitEditorInGroup" => Some((TabContextAction::SplitInGroup, None)),
                                    "workbench.action.joinEditorInGroup" => Some((TabContextAction::JoinInGroup, None)),
                                    _ => None,
                                };
                                if let Some((act, cmd)) = mapped {
                                    let id = vsc_menu_item_for_cmd(sub, se.title_key.as_str(), cmd, ctx.keymap, ctx.when_ctx, true);
                                    routes.push((id, act));
                                }
                            }
                        }
                    });
                    continue;
                }
                let mapped = match entry.command_id.as_str() {
                    "workbench.action.closeActiveEditor" => Some((t(nk::CTX_CLOSE), Some(CommandId::CLOSE_ACTIVE_EDITOR), true, TabContextAction::Close)),
                    "workbench.action.closeOtherEditors" => Some((t(nk::CTX_CLOSE_OTHERS), Some(CommandId::CLOSE_OTHER_EDITORS), true, TabContextAction::CloseOthers)),
                    "workbench.action.closeEditorsToTheRight" => Some((t(nk::CTX_CLOSE_RIGHT), Some(CommandId::CLOSE_EDITORS_TO_THE_RIGHT), true, TabContextAction::CloseToRight)),
                    "workbench.action.closeUnmodifiedEditors" => Some((t(nk::CTX_CLOSE_SAVED), Some(CommandId::CLOSE_SAVED_EDITORS), true, TabContextAction::CloseSaved)),
                    "workbench.action.closeEditorsInGroup" => Some((entry.title_key.as_str(), Some(CommandId::CLOSE_ALL_EDITORS), ctx.leaf_count > 0, TabContextAction::CloseAll)),
                    "copyFilePath" => Some((entry.title_key.as_str(), None, true, TabContextAction::CopyPath)),
                    "copyRelativeFilePath" => Some((t(nk::EXPLORER_COPY_REL_PATH), Some(CommandId::COPY_RELATIVE_FILE_PATH), true, TabContextAction::CopyRelativePath)),
                    "breadcrumbs.copyPath" => Some((entry.title_key.as_str(), None, true, TabContextAction::CopyBreadcrumbsPath)),
                    "revealFileInOS" => Some((entry.title_key.as_str(), None, true, TabContextAction::RevealInFinder)),
                    "revealInExplorer" => Some((entry.title_key.as_str(), None, true, TabContextAction::RevealInExplorerView)),
                    "workbench.action.keepEditor" => Some((entry.title_key.as_str(), None, is_preview, TabContextAction::KeepOpen)),
                    "workbench.action.pinEditor" | "workbench.action.unpinEditor" => Some((entry.title_key.as_str(), None, true, TabContextAction::TogglePin)),
                    "workbench.action.splitEditor" => Some((t(nk::MI_SPLIT_RIGHT), Some(CommandId::SPLIT_EDITOR), true, TabContextAction::SplitRight)),
                    _ => None,
                };
                if let Some((label, cmd, enabled, act)) = mapped {
                    let id = vsc_menu_item_for_cmd(menu, label, cmd, ctx.keymap, ctx.when_ctx, enabled);
                    routes.push((id, act));
                }
            }
        }
    });
    chosen.and_then(|id| routes.into_iter().find(|(rid, _)| *rid == id).map(|(_, a)| a))
}
