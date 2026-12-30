//! Group `More Actions` header menu and dirty-group close confirmation modal (`M10`).

use std::path::PathBuf;

use cpui::{Color, CursorIcon, Place, Rect, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::CommandId;

use crate::group_view::{GroupEvents, GroupRenderCtx};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Pending confirmation state when closing a group that contains unsaved (`is_dirty`) tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingGroupClose {
    /// Target leaf group ID awaiting confirmation.
    pub group_id: u64,
    /// Display filenames of dirty tabs in the target group (deduplicated).
    pub dirty_titles: Vec<String>,
    /// Workspace-relative paths of dirty tabs in the target group (deduplicated).
    pub dirty_paths: Vec<PathBuf>,
    // A dialog can outlive a reorder or a replacement in the same tab slot.
    tabs: Vec<(u64, u64, PathBuf)>,
    dirty_buffers: Vec<Option<crate::BufferId>>,
    groups: Vec<u64>,
    target: CloseTarget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseTarget {
    Tab(usize),
    Saved,
    Others,
    Right,
    All,
    Group,
}

/// User action emitted by the dirty-group close confirmation modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirtyGroupCloseAction {
    /// No button pressed this frame.
    None,
    /// Save all dirty tabs in the group and then close the group.
    SaveAllAndClose,
    /// Discard unsaved buffers (when unreferenced elsewhere) and close the group.
    DontSave,
    /// Dismiss modal and keep the group open.
    Cancel,
}

pub(crate) fn render_group_more_menu(
    ui: &mut Ui<'_>,
    group_id: u64,
    anchor: Rect,
    ctx: &GroupRenderCtx<'_>,
    events: &mut GroupEvents,
) {
    let menu_w = 216.0_f32;
    let x = (anchor.x + anchor.w - menu_w).clamp(8.0, (ctx.win_size.0 - menu_w - 8.0).max(8.0));
    let y = (anchor.y + anchor.h + 2.0).clamp(8.0, (ctx.win_size.1 - 240.0).max(8.0));
    let bg = to_cpui_color(ctx.theme.colors.side_bar_bg);
    let border = to_cpui_color(ctx.theme.colors.tab_border);
    let fg = to_cpui_color(ctx.theme.colors.editor_fg);
    let hover_bg = to_cpui_color(ctx.theme.colors.list_hover_bg);

    ui.overlay(Place::At(x, y))
        .shadow(10, 4, Color::hex(0x000000).alpha(0.35))
        .size(menu_w, 210.0)
        .bg(bg)
        .border(1, border)
        .rounded(6)
        .children(|ui| {
            ui.container(Style::column().w_fill().py(4)).children(|ui| {
                for (label, cmd) in [
                    ("Close Group", CommandId::CLOSE_EDITOR_GROUP),
                    ("Close Other Editors", CommandId::CLOSE_OTHER_EDITORS),
                    ("Close Saved Editors", CommandId::CLOSE_SAVED_EDITORS),
                    (
                        "Close Editors to the Right",
                        CommandId::CLOSE_EDITORS_TO_THE_RIGHT,
                    ),
                    ("Join All Groups", CommandId::JOIN_ALL_GROUPS),
                    ("Split Editor Down", CommandId::SPLIT_EDITOR_DOWN),
                    ("Move Editor Left", CommandId::MOVE_EDITOR_LEFT_GROUP),
                    ("Move Editor Right", CommandId::MOVE_EDITOR_RIGHT_GROUP),
                ] {
                    let (_, resp) = ui
                        .container(Style::row().w_fill().h(25).px(12).items_center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            ui.text(label).text_size(12).text_color(fg);
                        });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        events.more_menu_command = Some((group_id, cmd));
                    }
                }
            });
        });
}

/// Renders the non-blocking pure-CPU confirmation modal when closing a group with dirty tabs.
pub(crate) fn render_dirty_group_close_modal(
    ui: &mut Ui<'_>,
    pending: &PendingGroupClose,
    viewport: cpui::Rect,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    platform: rscode_workspace::Platform,
) -> DirtyGroupCloseAction {
    let modal_w = 420.0_f32.min(viewport.w.max(240.0));
    let count = pending.dirty_titles.len();
    let listed = if count == 1 { 0 } else { count.min(6) };
    let modal_h = (132.0 + listed as f32 * 18.0).min(280.0);
    let x = (viewport.x + (viewport.w - modal_w) * 0.5).max(viewport.x);
    let y = (viewport.y + (viewport.h - modal_h) * 0.35).max(viewport.y);
    let bg = to_cpui_color(theme.colors.side_bar_bg);
    let border = to_cpui_color(theme.colors.tab_border);
    let fg = to_cpui_color(theme.colors.editor_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let warn_fg = to_cpui_color(theme.colors.editor_warning_fg);

    let mut action = DirtyGroupCloseAction::None;
    ui.overlay(Place::At(x, y))
        .shadow(16, 6, Color::hex(0x000000).alpha(0.45))
        .size(modal_w, modal_h)
        .bg(bg)
        .border(1, border)
        .rounded(8)
        .children(|ui| {
            ui.container(Style::column().fill().p(16).gap(10).justify_between())
                .children(|ui| {
                    ui.column().gap(8).children(|ui| {
                        ui.row().gap(8).items_center().children(|ui| {
                            render_codicon(ui, icons, font_kinds, "warning", "⚠", 18.0, warn_fg);
                            let heading = if let [title] = pending.dirty_titles.as_slice() {
                                ui.text(format_args!("Do you want to save the changes you made to {title}?"))
                            } else {
                                ui.text(format_args!("Do you want to save the changes to the following {count} files?"))
                            };
                            heading.text_size(14).font_semibold().text_color(fg).line_clamp(2);
                        });
                        if listed > 0 {
                            ui.column().gap(2).pl(24).children(|ui| {
                                for title in pending.dirty_titles.iter().take(listed) {
                                    ui.text(title.as_str()).text_size(12).text_color(fg);
                                }
                                if count > listed {
                                    ui.text(format_args!("...and {} more", count - listed))
                                        .text_size(11)
                                        .text_color(muted);
                                }
                            });
                        }
                        ui.text("Your changes will be lost if you don't save them.")
                            .text_size(12)
                            .text_color(muted);
                    });

                    ui.row().w_fill().gap(8).justify_end().children(|ui| {
                        use crate::vsc_ui::{VscButton, VscButtonKind};
                        use DirtyGroupCloseAction::{Cancel, DontSave, SaveAllAndClose};
                        let primary = if matches!(pending.target, CloseTarget::Tab(_)) {
                            "Save"
                        } else {
                            "Save All & Close"
                        };
                        let save = (primary, VscButtonKind::Primary, SaveAllAndClose);
                        let cancel = ("Cancel", VscButtonKind::Secondary, Cancel);
                        let discard = ("Don't Save", VscButtonKind::Danger, DontSave);
                        // dialog.ts rearrangeButtons keeps Cancel next to the primary action.
                        let buttons = if cfg!(windows) && platform != rscode_workspace::Platform::MacOs {
                            [save, discard, cancel]
                        } else {
                            [discard, cancel, save]
                        };
                        for (label, kind, result) in buttons {
                            if VscButton::show(ui, label, kind, true).clicked() {
                                action = result;
                            }
                        }
                    });
                });
        });
    action
}

impl crate::WorkbenchApp {
    pub(crate) fn close_modal_json(&mut self) {
        if let Some(group) = &self.editor_groups.modal {
            self.request_close(&[group.id], CloseTarget::Tab(group.active_tab));
        }
    }

    pub(crate) fn dock_modal_json(&mut self) {
        if self.pending_close_group.is_some() {
            return;
        }
        let groups = &mut self.editor_groups;
        let Some(main) = groups.root.find_group_mut(groups.active_group_id) else {
            return;
        };
        let Some(modal) = groups.modal.take() else {
            return;
        };
        for tab in modal.tabs {
            let id = tab.id;
            main.open_or_focus(tab, false);
            if main.active_tab_ref().is_some_and(|existing| existing.id != id) {
                self.tab_views.remove(&id);
            }
        }
        self.sync_active_metadata();
        self.finish_modal_json(true);
    }

    /// Close Editor without an explicit target respects keyboard protection for sticky tabs.
    pub(crate) fn close_active_editor(&mut self) {
        if self.editor_groups.modal.is_some() {
            self.close_modal_json();
            return;
        }
        let Some(group) = self.editor_groups.active_group() else {
            return;
        };
        let Some(active) = group.active_tab_ref() else {
            self.request_close_editor_group(group.id);
            return;
        };
        if active.is_sticky
            && !matches!(
                self.resolved_settings()
                    .effective_value("workbench.editor.preventPinnedEditorClose", None)
                    .as_ref()
                    .and_then(|v| v.as_str()),
                Some("never" | "mouse")
            )
        {
            // editorCommands.ts:809–829 prefers an ordinary editor in this group.
            let recent = self.nav_history.recent_files();
            let next = self
                .editor_groups
                .leaf_ids()
                .into_iter()
                .filter_map(|id| {
                    let g = self.editor_groups.root.find_group(id)?;
                    g.tabs
                        .iter()
                        .enumerate()
                        .rev()
                        .filter(|(_, t)| !t.is_sticky)
                        .map(|(i, t)| {
                            let rank = recent
                                .iter()
                                .position(|p| *p == t.rel_path)
                                .unwrap_or(usize::MAX);
                            (id != group.id, rank, id, i)
                        })
                        .min_by_key(|item| item.1)
                })
                .min();
            if let Some((_, _, id, index)) = next {
                self.editor_groups.focus_group(id);
                if let Some(g) = self.editor_groups.active_group_mut() {
                    g.active_tab = index;
                }
                self.focus_editor_pending = true;
                self.sync_active_metadata();
            }
            return;
        }
        self.request_close(&[group.id], CloseTarget::Tab(group.active_tab));
    }

    /// Closing a group explicitly includes its sticky editors.
    pub fn request_close_editor_group(&mut self, group_id: u64) {
        self.request_close(&[group_id], CloseTarget::Group);
    }

    pub(crate) fn request_close(&mut self, groups: &[u64], target: CloseTarget) {
        if self.pending_close_group.is_some() || groups.is_empty() {
            return;
        }
        self.group_more_menu_open = None;
        let mut pending = PendingGroupClose {
            group_id: groups[0],
            dirty_titles: Vec::new(),
            dirty_paths: Vec::new(),
            tabs: Vec::new(),
            dirty_buffers: Vec::new(),
            groups: groups.to_vec(),
            target,
        };
        for &id in groups {
            let Some(group) = self.editor_groups.find_group(id) else {
                continue;
            };
            for (i, tab) in group.tabs.iter().enumerate() {
                let dirty = tab.is_dirty || (tab.kind == crate::TabKind::Text
                    && self.tab_buffer_entry(tab).is_some_and(|entry| entry.buffer.is_dirty()));
                let selected = match target {
                    CloseTarget::Saved => !tab.is_sticky && !dirty,
                    CloseTarget::Tab(index) => i == index,
                    CloseTarget::Group => true,
                    CloseTarget::All => !tab.is_sticky,
                    CloseTarget::Others => !tab.is_sticky && i != group.active_tab,
                    CloseTarget::Right => !tab.is_sticky && i > group.active_tab,
                };
                if !selected {
                    continue;
                }
                pending.tabs.push((id, tab.id, tab.rel_path.clone()));
                if dirty && !pending.dirty_paths.contains(&tab.rel_path) {
                    if self.retains_text_editor(groups, target, &tab.rel_path) {
                        continue;
                    }
                    pending
                        .dirty_buffers
                        .push(self.path_to_buffer.get(&tab.rel_path).copied());
                    pending.dirty_titles.push(tab.title.clone());
                    pending.dirty_paths.push(tab.rel_path.clone());
                }
            }
        }
        if pending.dirty_paths.is_empty() {
            self.finish_close(pending);
        } else {
            self.pending_close_group = Some(pending);
        }
    }

    // A dirty working copy only needs confirmation when its last text editor will close.
    fn retains_text_editor(&self, groups: &[u64], target: CloseTarget, path: &std::path::Path) -> bool {
        let modal_id = self.editor_groups.modal.as_ref().map(|group| group.id);
        self.editor_groups.leaf_ids().into_iter().chain(modal_id).any(|id| {
            self.editor_groups.find_group(id).is_some_and(|group| {
                group.tabs.iter().any(|tab| {
                    tab.kind == crate::TabKind::Text && tab.rel_path == path
                        && (!groups.contains(&id) || (target == CloseTarget::All && tab.is_sticky))
                })
            })
        })
    }

    fn finish_close(&mut self, pending: PendingGroupClose) {
        let mut removed = Vec::new();
        for (id, tab_id, path) in pending.tabs.into_iter().rev() {
            let Some(group) = self.editor_groups.find_group(id) else {
                continue;
            };
            let Some(index) = group
                .tabs
                .iter()
                .position(|t| t.id == tab_id && t.rel_path == path)
            else {
                continue;
            };
            let tab = &group.tabs[index];
            if tab.is_dirty
                && !pending.dirty_paths.contains(&path)
                && !self.retains_text_editor(&pending.groups, pending.target, &path)
            {
                continue;
            }
            if tab.is_sticky && !matches!(pending.target, CloseTarget::Group | CloseTarget::Tab(_))
            {
                continue;
            }
            if let Some(tab) = self.editor_groups.find_group_mut(id)
                .and_then(|group| group.close_tab(index))
            {
                if self.editor_groups.modal.as_ref().is_some_and(|g| g.id == id) {
                    self.tab_views.remove(&tab.id);
                }
                removed.push(tab);
            }
        }
        if pending.target == CloseTarget::Group || self.close_empty_groups {
            for id in pending.groups {
                if self
                    .editor_groups
                    .root
                    .find_group(id)
                    .is_some_and(|g| g.tabs.is_empty())
                {
                    self.editor_groups.close_group(id);
                }
            }
        }
        let modal_closed = self.editor_groups.modal.take_if(|g| g.tabs.is_empty()).is_some();
        if modal_closed {
            removed.retain(|tab| !self.retain_preferences_json(tab));
        }
        self.release_closed_tabs(removed);
        if modal_closed {
            self.finish_modal_json(false);
        } else {
            self.focus_editor_pending = true;
        }
    }

    /// Resolves the dirty-group close confirmation modal (`Save All & Close` / `Don't Save` / `Cancel`).
    pub fn resolve_pending_group_close(&mut self, action: DirtyGroupCloseAction) {
        let Some(pending) = self.pending_close_group.take() else {
            return;
        };
        // Reopening a path can replace a buffer while the old dialog is still visible.
        if pending
            .dirty_paths
            .iter()
            .zip(&pending.dirty_buffers)
            .any(|(path, id)| self.path_to_buffer.get(path) != id.as_ref())
        {
            self.focus_editor_pending = true;
            return;
        }
        match action {
            DirtyGroupCloseAction::None => {
                self.pending_close_group = Some(pending);
            }
            DirtyGroupCloseAction::Cancel => {
                self.focus_editor_pending = true;
            }
            DirtyGroupCloseAction::DontSave => {
                self.finish_close(pending);
            }
            DirtyGroupCloseAction::SaveAllAndClose => {
                let mut all_saved = true;
                for rel in &pending.dirty_paths {
                    let Some(&buf_id) = self.path_to_buffer.get(rel) else {
                        all_saved = false;
                        break;
                    };
                    if (rel.is_relative() && self.workspace_index.is_none())
                        || !self.save_buffer_by_id(buf_id)
                    {
                        all_saved = false;
                    }
                }
                if all_saved {
                    self.finish_close(pending);
                } else {
                    self.pending_close_group = Some(pending);
                }
            }
        }
    }

    /// Closes `group_id` immediately without prompting for dirty tabs.
    pub fn force_close_editor_group(&mut self, group_id: u64) {
        let removed = self.editor_groups.close_group(group_id);
        self.group_more_menu_open = None;
        self.release_closed_tabs(removed);
        self.focus_editor_pending = true;
    }
}

/// Renders the untitled multi-root workspace close prompt modal when active (`DRS-330`).
pub(crate) fn render_untitled_workspace_close_modal(
    app: &mut crate::WorkbenchApp,
    ui: &mut Ui<'_>,
    viewport: Rect,
) {
    use crate::multi_root::UntitledCloseAction;
    if !app.multi_root.pending_untitled_close_prompt {
        return;
    }
    let modal_w = 430.0_f32.min(viewport.w.max(260.0));
    let modal_h = 152.0_f32;
    let x = (viewport.x + (viewport.w - modal_w) * 0.5).max(viewport.x);
    let y = (viewport.y + (viewport.h - modal_h) * 0.35).max(viewport.y);
    let bg = to_cpui_color(app.colors.side_bar_bg);
    let border = to_cpui_color(app.colors.tab_border);
    let fg = to_cpui_color(app.colors.editor_fg);
    let muted = to_cpui_color(app.colors.tab_inactive_fg);
    let warn_fg = to_cpui_color(app.colors.editor_warning_fg);
    let icons = if app.is_dark_theme {
        &app.icon_theme_dark
    } else {
        &app.icon_theme_light
    };

    let mut act = UntitledCloseAction::None;
    ui.overlay(Place::At(x, y))
        .shadow(16, 6, Color::hex(0x000000).alpha(0.45))
        .size(modal_w, modal_h)
        .bg(bg)
        .border(1, border)
        .rounded(8)
        .children(|ui| {
            ui.container(Style::column().fill().p(16).gap(10).justify_between())
                .children(|ui| {
                    ui.column().gap(6).children(|ui| {
                        ui.row().gap(8).items_center().children(|ui| {
                            render_codicon(
                                ui,
                                icons,
                                app.font_kinds,
                                "warning",
                                "⚠",
                                16.0,
                                warn_fg,
                            );
                            ui.text("Do you want to save your workspace configuration?")
                                .text_sm()
                                .font_semibold()
                                .text_color(fg);
                        });
                        ui.text(
                            "Save as a .code-workspace file, keep for next session, or discard.",
                        )
                        .text_size(11)
                        .text_color(muted);
                    });
                    ui.row().w_fill().gap(6).justify_end().children(|ui| {
                        use crate::vsc_ui::{VscButton, VscButtonKind};
                        if VscButton::show(ui, "Cancel", VscButtonKind::Secondary, true).clicked() {
                            act = UntitledCloseAction::Cancel;
                        }
                        if VscButton::show(ui, "Discard", VscButtonKind::Danger, true).clicked() {
                            act = UntitledCloseAction::DiscardAndClose;
                        }
                        if VscButton::show(ui, "Keep", VscButtonKind::Secondary, true).clicked() {
                            act = UntitledCloseAction::KeepForNextSession;
                        }
                        if VscButton::show(ui, "Save As...", VscButtonKind::Primary, true).clicked()
                        {
                            act = UntitledCloseAction::SaveWorkspaceAs;
                        }
                    });
                });
        });

    match act {
        UntitledCloseAction::None => {}
        UntitledCloseAction::Cancel => {
            app.multi_root.pending_untitled_close_prompt = false;
        }
        UntitledCloseAction::KeepForNextSession => {
            app.multi_root.pending_untitled_close_prompt = false;
            app.multi_root.allow_close_without_prompt = true;
            app.multi_root.pending_save_session = true;
        }
        UntitledCloseAction::DiscardAndClose => {
            app.multi_root.pending_untitled_close_prompt = false;
            app.multi_root.allow_close_without_prompt = true;
        }
        UntitledCloseAction::SaveWorkspaceAs => {
            app.multi_root.pending_untitled_close_prompt = false;
            if let Some(parent) = app
                .multi_root
                .workspace
                .roots()
                .first()
                .and_then(|r| r.root_path.parent())
                .map(std::path::Path::to_path_buf)
            {
                app.multi_root.pending_save_workspace =
                    Some(parent.join("workspace.code-workspace"));
            }
        }
    }
}
