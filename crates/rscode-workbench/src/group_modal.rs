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
) -> DirtyGroupCloseAction {
    let modal_w = 420.0_f32.min(viewport.w.max(240.0));
    let listed = pending.dirty_titles.len().min(6);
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
                            ui.text("Do you want to save the changes?")
                                .text_size(14)
                                .font_semibold()
                                .text_color(fg);
                        });
                        let count = pending.dirty_titles.len();
                        let subtitle = if count == 1 {
                            "1 unsaved file in this editor group will be closed."
                        } else {
                            "Unsaved files in this editor group will be closed."
                        };
                        ui.text(subtitle).text_size(12).text_color(muted);
                        ui.column().gap(2).pl(24).children(|ui| {
                            for title in pending.dirty_titles.iter().take(6) {
                                ui.text(title.as_str()).text_size(12).text_color(fg);
                            }
                            if count > 6 {
                                ui.text(format_args!("...and {} more", count - 6))
                                    .text_size(11)
                                    .text_color(muted);
                            }
                        });
                    });

                    ui.row().w_fill().gap(8).justify_end().children(|ui| {
                        if ui.button("Cancel").ghost().small().clicked() {
                            action = DirtyGroupCloseAction::Cancel;
                        }
                        if ui.button("Don't Save").danger().small().clicked() {
                            action = DirtyGroupCloseAction::DontSave;
                        }
                        if ui.button("Save All & Close").primary().small().clicked() {
                            action = DirtyGroupCloseAction::SaveAllAndClose;
                        }
                    });
                });
        });
    action
}

impl crate::WorkbenchApp {
    /// Attempts to close `group_id`, opening a confirmation modal if any tab is dirty.
    pub fn request_close_editor_group(&mut self, group_id: u64) {
        self.group_more_menu_open = None;
        let mut dirty_titles = Vec::new();
        let mut dirty_paths = Vec::new();
        let mut seen = std::collections::HashSet::new();
        if let Some(group) = self.editor_groups.root.find_group(group_id) {
            for tab in &group.tabs {
                if tab.is_dirty && seen.insert(tab.rel_path.clone()) {
                    dirty_titles.push(tab.title.clone());
                    dirty_paths.push(tab.rel_path.clone());
                }
            }
        }
        if dirty_paths.is_empty() {
            self.force_close_editor_group(group_id);
        } else {
            self.pending_close_group = Some(PendingGroupClose {
                group_id,
                dirty_titles,
                dirty_paths,
            });
        }
    }

    /// Resolves the dirty-group close confirmation modal (`Save All & Close` / `Don't Save` / `Cancel`).
    pub fn resolve_pending_group_close(&mut self, action: DirtyGroupCloseAction) {
        let Some(pending) = self.pending_close_group.take() else {
            return;
        };
        match action {
            DirtyGroupCloseAction::None => {
                self.pending_close_group = Some(pending);
            }
            DirtyGroupCloseAction::Cancel => {
                self.focus_editor_pending = true;
            }
            DirtyGroupCloseAction::DontSave => {
                self.force_close_editor_group(pending.group_id);
            }
            DirtyGroupCloseAction::SaveAllAndClose => {
                let mut all_saved = true;
                for rel in &pending.dirty_paths {
                    if let Some(&buf_id) = self.path_to_buffer.get(rel)
                        && !self.save_buffer_by_id(buf_id)
                    {
                        all_saved = false;
                    }
                }
                if all_saved {
                    self.force_close_editor_group(pending.group_id);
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
                            render_codicon(ui, icons, app.font_kinds, "warning", "⚠", 16.0, warn_fg);
                            ui.text("Do you want to save your workspace configuration?")
                                .text_sm()
                                .font_semibold()
                                .text_color(fg);
                        });
                        ui.text("Save as a .code-workspace file, keep for next session, or discard.")
                            .text_size(11)
                            .text_color(muted);
                    });
                    ui.row().w_fill().gap(6).justify_end().children(|ui| {
                        if ui.button("Cancel").ghost().small().clicked() {
                            act = UntitledCloseAction::Cancel;
                        }
                        if ui.button("Discard").danger().small().clicked() {
                            act = UntitledCloseAction::DiscardAndClose;
                        }
                        if ui.button("Keep").ghost().small().clicked() {
                            act = UntitledCloseAction::KeepForNextSession;
                        }
                        let (_, save_r) = ui
                            .container(
                                Style::row()
                                    .h(26)
                                    .px(10)
                                    .rounded(4)
                                    .bg(to_cpui_color(app.colors.activity_bar_active_border))
                                    .center(),
                            )
                            .children_with_response(|ui| {
                                ui.text("Save As...")
                                    .text_size(11)
                                    .font_semibold()
                                    .text_color(Color::hex(0xFFFFFF));
                            });
                        if save_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if save_r.clicked() {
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
                app.multi_root.pending_save_workspace = Some(parent.join("workspace.code-workspace"));
            }
        }
    }
}
