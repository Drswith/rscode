//! Editor group header action toolbar and `MenuId.EditorTitle` dropdown
//! extracted from `group_view/tabs.rs`.
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/browser/parts/editor/media/multieditortabscontrol.css`
//! - `src/vs/base/browser/ui/actionbar/actionbar.css`

use cpui::{CursorIcon, Rect, Side, Style, Ui};
use rscode_workspace::CommandId;

use super::tabs::TabPalette;
use super::{GroupEvents, GroupRenderCtx};
use crate::editor_groups::{EditorGroup, TabKind};
use crate::group_modal::render_group_more_menu;
use crate::keybindings_editor::KeybindingsEditorAction;
use crate::menus::TabContextAction;
use crate::render_codicon;
use crate::settings_editor::{SettingsEditorAction, SettingsScopeTab};
use crate::tooltip::workbench_tooltip;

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
        Style::row()
            .h(row_h)
            .pr(5)
            .gap(4)
            .bg(pal.inactive_bg)
            .items_center()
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
                            ui,
                            ctx.icons,
                            ctx.font_kinds,
                            "go-to-file",
                            "{}",
                            14.0,
                            pal.inactive_fg,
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
                crate::vsc_ui::action::context(ui, &json_r, CommandId::OPEN_SETTINGS_JSON.0);
                if crate::vsc_ui::action::button(ui, &json_r, "editor.title", true) {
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
                            ui,
                            ctx.icons,
                            ctx.font_kinds,
                            "go-to-file",
                            "{}",
                            14.0,
                            pal.inactive_fg,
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
                crate::vsc_ui::action::context(ui, &json_r, CommandId::OPEN_KEYBINDINGS_JSON.0);
                if crate::vsc_ui::action::button(ui, &json_r, "editor.title", true) {
                    events.keybindings_editor_action = KeybindingsEditorAction::OpenKeybindingsJson;
                }
            }
            _ => {}
        }
        let diff = match active_kind {
            Some(TabKind::Diff { diff_id }) => ctx.diff_tabs.get(&diff_id),
            _ => None,
        };
        // Standalone in-memory diffs have no workspace file and keep navigation in the diff header.
        let workspace_diff = diff.is_some() && ctx.workspace_root.is_some();
        let buttons = [
            if matches!(active_kind, Some(TabKind::Terminal { .. })) {
                let id = crate::app::terminal::SAME_GROUP;
                (id.0, "New Terminal", "plus", "+", Some(id))
            } else {
                (if workspace_diff { "git.openFile" } else { "" }, "Open File", "go-to-file", "↗", None)
            },
            (
                if workspace_diff {
                    CommandId::DIFF_PREV_CHANGE.0
                } else {
                    ""
                },
                "Previous Change",
                "arrow-up",
                "↑",
                Some(CommandId::DIFF_PREV_CHANGE),
            ),
            (
                if workspace_diff {
                    CommandId::DIFF_NEXT_CHANGE.0
                } else {
                    ""
                },
                "Next Change",
                "arrow-down",
                "↓",
                Some(CommandId::DIFF_NEXT_CHANGE),
            ),
            (
                CommandId::SPLIT_EDITOR.0,
                "Split Editor Right",
                "split-horizontal",
                "◫",
                Some(CommandId::SPLIT_EDITOR),
            ),
        ];
        let mut target = crate::menus::MenuWhenEnv::from_when_context(ctx.when_ctx);
        target.side_by_side_active = diff.is_some();
        let toolbar = crate::vsc_ui::action::Toolbar::new(ui, "editor.title", buttons.map(|b| b.0))
            .with_context(&target)
            .with_titles(buttons.map(|b| b.1))
            .with_overflow();
        // multiEditorTabsControl.ts:2017 keeps secondary actions in inactive groups.
        let show_primary = !ctx.shell_metrics.is_modern() || group_id == ctx.active_group_id;
        let mut primary = None;
        for (i, (id, label, icon, fallback, command)) in buttons.iter().copied().enumerate() {
            if !show_primary || id.is_empty() || !toolbar.visible(i) {
                continue;
            }
            let (_, button) = ui
                .container(Style::row().size(22, 22).rounded(4).center())
                .hover(|s| s.bg(pal.toolbar_hover_bg))
                .active(|s| s.bg(pal.toolbar_active_bg))
                .children_with_response(|ui| {
                    render_codicon(
                        ui,
                        ctx.icons,
                        ctx.font_kinds,
                        icon,
                        fallback,
                        16.0,
                        action_fg,
                    );
                });
            if button.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            workbench_tooltip(
                ui,
                &button,
                label,
                command,
                Side::Bottom,
                ctx.keymap,
                ctx.when_ctx,
            );
            if toolbar.attach(ui, &button, i) {
                primary = Some(i);
            }
        }

        if ctx.leaf_count > 1 && (!ctx.shell_metrics.is_modern() || group.tabs.is_empty()) {
            let (_, close_g_r) = ui
                .container(Style::row().size(22, 22).rounded(4).center())
                .hover(|s| s.bg(pal.toolbar_hover_bg))
                .active(|s| s.bg(pal.toolbar_active_bg))
                .children_with_response(|ui| {
                    render_codicon(
                        ui,
                        ctx.icons,
                        ctx.font_kinds,
                        "close",
                        "×",
                        14.0,
                        pal.inactive_fg,
                    );
                });
            group_close_rects.push((group_id, close_g_r.rect()));
            if close_g_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            workbench_tooltip(
                ui,
                &close_g_r,
                "Close Group",
                Some(CommandId::CLOSE_EDITOR_GROUP),
                Side::Bottom,
                ctx.keymap,
                ctx.when_ctx,
            );
            crate::vsc_ui::action::context(ui, &close_g_r, CommandId::CLOSE_EDITOR_GROUP.0);
            if crate::vsc_ui::action::button(ui, &close_g_r, "editor.title", true) {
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
                    ui,
                    ctx.icons,
                    ctx.font_kinds,
                    "ellipsis",
                    "⋯",
                    16.0,
                    more_fg,
                );
            });
        let more_rect = more_r.rect();
        group_more_rects.push((group_id, more_rect));
        if more_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        workbench_tooltip(
            ui,
            &more_r,
            "More Actions...",
            None,
            Side::Bottom,
            ctx.keymap,
            ctx.when_ctx,
        );
        toolbar.attach_overflow(ui, &more_r);
        let mut hidden = Vec::new();
        let mut routes = Vec::new();
        let mut tabs = Vec::new();
        let mut diff_view = None;
        let mut lock = None;
        let choice = crate::vsc_ui::vsc_dropdown_menu(ui, &more_r, |menu| {
            for (i, (id, label, ..)) in buttons.iter().copied().enumerate() {
                if !id.is_empty() && (!show_primary || !toolbar.visible(i)) {
                    let item = menu.item(label).disabled(!toolbar.enabled(i)).id();
                    if toolbar.enabled(i) {
                        hidden.push((item, i));
                    }
                }
            }
            menu.separator();
            if let Some(diff) = diff {
                menu.submenu("Diff View", |sub| {
                    for (label, inline) in [("Inline", true), ("Side by Side", false)] {
                        let id = sub.item(label).checked(inline == diff.inline_mode).id();
                        if inline != diff.inline_mode {
                            diff_view = Some(id);
                        }
                    }
                });
                menu.separator();
            }
            lock = group_menu(menu, group, ctx, &mut routes, &mut tabs);
        });
        if let Some(choice) = choice {
            if let Some((_, i)) = hidden.into_iter().find(|(id, _)| *id == choice) {
                primary = Some(i);
            } else if let Some((_, idx)) = tabs.into_iter().find(|(id, _)| *id == choice) {
                events.select_tab = Some((group_id, idx));
            } else if let Some((_, act)) = routes.into_iter().find(|(id, _)| *id == choice) {
                events.tab_context_action = Some((group_id, group.active_tab, act));
            } else if diff_view == Some(choice) {
                events.more_menu_command = Some((group_id, CommandId::DIFF_TOGGLE_INLINE));
            } else if lock == Some(choice) {
                events.more_menu_command = Some((group_id, crate::editor_groups::TOGGLE_LOCK_GROUP));
            }
        }
        if let Some(i) = primary {
            if let Some(cmd) = buttons[i].4 {
                events.more_menu_command = Some((group_id, cmd));
            } else if let Some(diff) = diff {
                events.tab_context_action = Some((
                    group_id,
                    group.active_tab,
                    TabContextAction::OpenBreadcrumbFile(diff.rel_path.clone()),
                ));
            }
        }
        if ctx.leaf_count > 1 && ctx.group_more_menu_open == Some(group_id) {
            render_group_more_menu(ui, group_id, more_rect, ctx, events);
        }
    });
}

// editor.contribution.ts:514–521. The overflow is scoped to an editor group,
// whereas EditorTitleContext is for one particular tab.
fn group_menu(
    menu: &mut crate::vsc_ui::VscMenuBuilder,
    group: &EditorGroup,
    ctx: &GroupRenderCtx<'_>,
    routes: &mut Vec<(usize, TabContextAction)>,
    tabs: &mut Vec<(usize, usize)>,
) -> Option<usize> {
    use crate::menus::{MenuId, MenuWhenEnv, global_menu_registry};
    let mut env = MenuWhenEnv::from_when_context(ctx.when_ctx);
    env.multiple_editor_groups = ctx.leaf_count > 1;
    let mut lock = None;
    for items in global_menu_registry().eval_menu_grouped_with_env(MenuId::EditorTitle, &env) {
        for entry in items {
            let title = entry.title_key.as_str();
            let (item, action) = match entry.command_id.as_str() {
                "workbench.action.showEditorsInGroup" if !group.tabs.is_empty() => {
                    menu.submenu(title, |sub| {
                        for (index, tab) in group.tabs.iter().enumerate() {
                            let id = sub.item(&tab.title).checked(index == group.active_tab).id();
                            tabs.push((id, index));
                        }
                    });
                    continue;
                }
                "workbench.action.closeEditorsInGroup" => (
                    menu.item(title).disabled(group.tabs.is_empty()),
                    TabContextAction::CloseAll,
                ),
                "workbench.action.closeUnmodifiedEditors" => (
                    menu.item(title)
                        .disabled(group.tabs.iter().all(|t| t.is_dirty)),
                    TabContextAction::CloseSaved,
                ),
                "workbench.action.toggleKeepEditors" => (
                    menu.item(title).checked(ctx.enable_preview),
                    TabContextAction::TogglePreview,
                ),
                "workbench.action.configureEditor" => (
                    menu.item(title),
                    TabContextAction::ConfigureEditors { tabs: false },
                ),
                "workbench.action.toggleEditorGroupLock" => {
                    lock = Some(menu.item(title).checked(group.is_locked).id());
                    continue;
                }
                "workbench.action.toggleMaximizeEditorGroup" => {
                    menu.item(title).disabled(true);
                    continue;
                }
                _ => continue,
            };
            routes.push((item.id(), action));
        }
        menu.separator();
    }
    lock
}
