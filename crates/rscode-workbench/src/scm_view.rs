//! Source Control sidebar viewlet (`Ctrl+Shift+G`), commit input, staged/changes groups,
//! discard confirmation prompt, and zero-alloc cached badge/branch strings (`M5-AC3`).

use std::collections::HashMap;
use std::path::PathBuf;

use cpui::{Color, CursorIcon, Key, Side, Style, Ui};
use rscode_syntax::LanguageId;
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, GitFileStatus, GitScmSnapshot, KeychordMachine, ScmFileEntry, WhenContext};

use crate::extensions::ExtensionsState;
use crate::menus::ScmRowContextAction;
use crate::menus::builders::render_scm_row_menu;
use crate::tooltip::workbench_tooltip;
use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};

/// Actions emitted by the Source Control sidebar viewlet during `App::ui()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScmAction {
    /// No user action this frame.
    None,
    /// Commit staged changes using `commit_message`.
    Commit,
    /// Trigger an asynchronous `GitScmWorker` refresh.
    Refresh,
    /// Stage all working-tree changes.
    StageAll,
    /// Unstage all staged changes.
    UnstageAll,
    /// Stage a single file.
    StageFile(PathBuf),
    /// Unstage a single file.
    UnstageFile(PathBuf),
    /// User clicked Discard Changes (`↺`) — opens inline confirmation prompt first.
    RequestDiscard(PathBuf),
    /// User confirmed discarding changes for `path`.
    ConfirmDiscard(PathBuf),
    /// User canceled the inline discard confirmation prompt.
    CancelDiscard,
    /// Single-click on a changed file opens a preview Diff tab.
    OpenDiff {
        /// Repository-relative file path.
        rel_path: PathBuf,
        /// `true` for `HEAD` vs Index; `false` for `HEAD` vs Working Tree.
        staged: bool,
    },
    /// Open the underlying working-tree file directly in the editor.
    OpenFile(PathBuf),
    /// Invoke an extension command mounted via `contributes.menus` (`scm/resourceState/context`).
    ExtensionCommand(String),
}

/// Persistent UI state for the `ActivityView::SourceControl` sidebar.
#[derive(Debug)]
pub struct ScmViewState {
    /// Multi-line commit message input text.
    pub commit_message: String,
    /// Whether the `Staged Changes` section is expanded.
    pub staged_expanded: bool,
    /// Whether the `Changes` section is expanded.
    pub changes_expanded: bool,
    /// File awaiting inline discard confirmation so accidental clicks cannot destroy work.
    pub pending_discard: Option<PathBuf>,
    /// Inline error banner (e.g. empty commit message or Git command stderr).
    pub error_message: Option<String>,
    /// Optional informational message (e.g. `"Committed"`).
    pub status_message: Option<String>,
    /// Whether the commit message input currently holds keyboard focus.
    pub commit_input_focused: bool,
    /// One-shot flag requesting focus on the commit message input next frame.
    pub focus_commit_pending: bool,
    /// Latest SCM snapshot received from `GitScmWorker`.
    snapshot: Option<GitScmSnapshot>,
    /// Cached uncommitted count (`staged.len() + working_tree.len()`).
    uncommitted_count: usize,
    /// Pre-formatted Activity Bar badge count (zero steady-frame alloc).
    uncommitted_count_str: String,
    /// Pre-formatted Status Bar branch + ahead/behind string (zero steady-frame alloc).
    status_branch_label: String,
    /// Pre-formatted `Staged Changes (N)` header string (zero steady-frame alloc).
    staged_header: String,
    /// Pre-formatted `Changes (N)` header string (zero steady-frame alloc).
    changes_header: String,
    /// Pre-formatted discard confirmation message for `pending_discard`.
    pending_discard_prompt: String,
    /// Whether `resolve_git_dir` has already been probed for the current workspace (prevents per-frame allocs).
    pub(crate) git_probed: bool,
}

impl Default for ScmViewState {
    fn default() -> Self {
        Self {
            commit_message: String::new(),
            staged_expanded: true,
            changes_expanded: true,
            pending_discard: None,
            error_message: None,
            status_message: None,
            commit_input_focused: false,
            focus_commit_pending: false,
            snapshot: None,
            uncommitted_count: 0,
            uncommitted_count_str: String::new(),
            status_branch_label: String::new(),
            staged_header: "Staged Changes (0)".to_owned(),
            changes_header: "Changes (0)".to_owned(),
            pending_discard_prompt: String::new(),
            git_probed: false,
        }
    }
}

impl ScmViewState {
    /// Installs a fresh [`GitScmSnapshot`] and updates all cached display strings once.
    pub fn set_snapshot(&mut self, snap: GitScmSnapshot) {
        let staged_len = snap.staged.len();
        let wt_len = snap.working_tree.len();
        let total = staged_len + wt_len;

        self.uncommitted_count = total;
        self.uncommitted_count_str.clear();
        if total > 0 {
            use std::fmt::Write as _;
            let _ = write!(&mut self.uncommitted_count_str, "{total}");
        }

        self.staged_header.clear();
        self.changes_header.clear();
        {
            use std::fmt::Write as _;
            let _ = write!(&mut self.staged_header, "Staged Changes ({staged_len})");
            let _ = write!(&mut self.changes_header, "Changes ({wt_len})");
        }

        self.status_branch_label.clear();
        if let Some(branch) = &snap.branch {
            self.status_branch_label.push_str(branch);
        } else {
            self.status_branch_label.push_str("DETACHED");
        }
        if snap.ahead > 0 || snap.behind > 0 {
            use std::fmt::Write as _;
            let _ = write!(&mut self.status_branch_label, " ↑{} ↓{}", snap.ahead, snap.behind);
        }

        if let Some(pending) = &self.pending_discard
            && !snap.working_tree.iter().any(|e| &e.rel_path == pending)
        {
            self.pending_discard = None;
            self.pending_discard_prompt.clear();
        }

        self.snapshot = Some(snap);
    }

    /// Clears the stored SCM snapshot (e.g. when switching to a non-Git workspace).
    pub fn clear_snapshot(&mut self) {
        self.snapshot = None;
        self.uncommitted_count = 0;
        self.uncommitted_count_str.clear();
        self.status_branch_label.clear();
        self.staged_header = "Staged Changes (0)".to_owned();
        self.changes_header = "Changes (0)".to_owned();
        self.pending_discard = None;
        self.pending_discard_prompt.clear();
        self.error_message = None;
        self.status_message = None;
    }

    /// Returns the latest [`GitScmSnapshot`], if a Git repository is attached.
    #[must_use]
    pub fn snapshot(&self) -> Option<&GitScmSnapshot> {
        self.snapshot.as_ref()
    }

    /// Returns the total uncommitted file count (`staged + working_tree`).
    #[must_use]
    pub const fn uncommitted_count(&self) -> usize {
        self.uncommitted_count
    }

    /// Returns the cached uncommitted count string (empty when zero, zero allocations).
    #[must_use]
    pub fn uncommitted_badge_str(&self) -> Option<&str> {
        if self.uncommitted_count > 0 {
            Some(self.uncommitted_count_str.as_str())
        } else {
            None
        }
    }

    /// Returns the cached branch + `↑ahead ↓behind` Status Bar label (zero allocations).
    #[must_use]
    pub fn status_branch_label(&self) -> Option<&str> {
        if self.snapshot.is_some() && !self.status_branch_label.is_empty() {
            Some(self.status_branch_label.as_str())
        } else {
            None
        }
    }

    /// Updates the displayed branch label immediately after a Status Bar checkout.
    pub fn set_status_branch_label(&mut self, branch: &str) {
        self.status_branch_label.clear();
        self.status_branch_label.push_str(branch);
    }

    /// Builds an Explorer `rel_path -> GitFileStatus` badge map from the latest snapshot.
    #[must_use]
    pub fn explorer_git_statuses(&self) -> HashMap<PathBuf, GitFileStatus> {
        let Some(snap) = &self.snapshot else {
            return HashMap::new();
        };
        let mut map = HashMap::with_capacity(snap.staged.len() + snap.working_tree.len());
        for entry in &snap.staged {
            map.insert(entry.rel_path.clone(), entry.status);
        }
        // Working-tree status overrides staged status when both exist (matches VS Code Explorer).
        for entry in &snap.working_tree {
            map.insert(entry.rel_path.clone(), entry.status);
        }
        map
    }

    /// Sets the file awaiting discard confirmation and pre-formats its prompt string.
    pub fn request_discard(&mut self, rel_path: PathBuf) {
        let name = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");
        self.pending_discard_prompt.clear();
        {
            use std::fmt::Write as _;
            let _ = write!(&mut self.pending_discard_prompt, "Discard changes in {name}?");
        }
        self.pending_discard = Some(rel_path);
    }

    /// Cancels any active inline discard confirmation prompt.
    pub fn cancel_discard(&mut self) {
        self.pending_discard = None;
        self.pending_discard_prompt.clear();
    }

    /// Renders the Source Control sidebar viewlet (zero steady-frame allocations when idle).
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        ui: &mut Ui<'_>,
        theme: &ThemePackage,
        icons: &VsCodeIconTheme,
        icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
        font_kinds: WorkbenchFontKinds,
        keymap: &KeychordMachine,
        when_ctx: WhenContext,
        extensions: Option<&ExtensionsState>,
    ) -> ScmAction {
        let colors = &theme.colors;
        let fg = to_cpui_color(colors.side_bar_fg);
        let muted = to_cpui_color(colors.tab_inactive_fg);
        let hover_bg = to_cpui_color(colors.list_hover_bg);
        let err_fg = to_cpui_color(colors.editor_error_fg);
        let err_bg = err_fg.alpha(0.14);
        let warn_fg = to_cpui_color(colors.editor_warning_fg);
        let warn_bg = warn_fg.alpha(0.14);
        let accent_bg = to_cpui_color(colors.activity_bar_active_border);

        let mut action = ScmAction::None;
        let mut commit_focused = false;

        ui.column().fill().px(8).gap(6).children(|ui| {
            // Toolbar row with Refresh action
            ui.row().w_fill().items_center().justify_between().children(|ui| {
                ui.text("Changes")
                    .text_size(11)
                    .font_semibold()
                    .text_color(muted);
                let (_, refresh_r) = ui
                    .container(Style::row().size(22, 20).rounded(3).center())
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "refresh", "↻", 13.0, fg);
                    });
                if refresh_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                workbench_tooltip(ui, &refresh_r, "Refresh", Some(CommandId::GIT_REFRESH), Side::Bottom, keymap, when_ctx);
                if refresh_r.clicked() {
                    action = ScmAction::Refresh;
                }
            });

            // Multi-line Commit Message input (Cmd/Ctrl+Enter commits directly)
            let mut msg_input = ui
                .text_input(&mut self.commit_message)
                .multiline(3)
                .placeholder("Message (Cmd+Enter to commit)")
                .w_fill()
                .small();
            if self.focus_commit_pending {
                msg_input = msg_input.autofocus();
                self.focus_commit_pending = false;
            }
            let msg_resp = msg_input.response();
            if msg_resp.focused() {
                commit_focused = true;
                if ui.input().command && ui.take_key(Key::Enter) {
                    action = ScmAction::Commit;
                }
            }

            // Primary Commit button
            let (_, commit_btn) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .h(26)
                        .rounded(3)
                        .bg(accent_bg)
                        .center()
                        .gap(6),
                )
                .hover(|s| s.bg(accent_bg.alpha(0.85)))
                .children_with_response(|ui| {
                    render_codicon(
                        ui,
                        icons,
                        font_kinds,
                        "check",
                        "✓",
                        13.0,
                        Color::hex(0xFFFFFF),
                    );
                    ui.text("Commit")
                        .text_sm()
                        .font_semibold()
                        .text_color(Color::hex(0xFFFFFF));
                });
            if commit_btn.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if commit_btn.clicked() {
                action = ScmAction::Commit;
            }

            // Inline error banner
            if let Some(err) = &self.error_message {
                ui.container(
                    Style::row()
                        .w_fill()
                        .px(8)
                        .py(6)
                        .rounded(3)
                        .bg(err_bg)
                        .border(1, err_fg.alpha(0.45)),
                )
                .children(|ui| {
                    ui.text(err.as_str())
                        .text_size(11)
                        .truncate()
                        .w_fill()
                        .text_color(err_fg);
                });
            } else if let Some(status) = &self.status_message {
                ui.text(status.as_str())
                    .text_size(11)
                    .truncate()
                    .w_fill()
                    .text_color(muted);
            }

            // Inline Discard confirmation modal/prompt
            if let Some(pending_path) = self.pending_discard.clone() {
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(8)
                        .gap(6)
                        .rounded(4)
                        .bg(warn_bg)
                        .border(1, warn_fg.alpha(0.55)),
                )
                .children(|ui| {
                    ui.text(self.pending_discard_prompt.as_str())
                        .text_size(11)
                        .font_semibold()
                        .truncate()
                        .w_fill()
                        .text_color(fg);
                    ui.row().w_fill().gap(6).justify_end().children(|ui| {
                        if ui.button("Cancel").ghost().small().clicked() {
                            action = ScmAction::CancelDiscard;
                        }
                        if ui.button("Discard").danger().small().clicked() {
                            action = ScmAction::ConfirmDiscard(pending_path);
                        }
                    });
                });
            }

            // Collapsible Staged Changes & Changes sections
            let Some(snap) = &self.snapshot else {
                ui.text("No Git repository open.")
                    .text_size(11)
                    .text_color(muted);
                return;
            };

            ui.scroll().fill().children(|ui| {
                ui.column().w_fill().gap(4).children(|ui| {
                    // Staged Changes group (visible when non-empty)
                    if !snap.staged.is_empty() {
                        let (_, hdr_resp) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(22)
                                    .px(2)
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
                                        if self.staged_expanded {
                                            "chevron-down"
                                        } else {
                                            "chevron-right"
                                        },
                                        if self.staged_expanded { "▾" } else { "▸" },
                                        12.0,
                                        muted,
                                    );
                                    ui.text(self.staged_header.as_str())
                                        .text_size(11)
                                        .font_semibold()
                                        .text_color(fg);
                                });
                                let (_, unstage_all_r) = ui
                                    .container(Style::row().size(20, 18).rounded(3).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui, icons, font_kinds, "remove", "-", 13.0, fg,
                                        );
                                    });
                                if unstage_all_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                workbench_tooltip(ui, &unstage_all_r, "Unstage All Changes", Some(CommandId::GIT_UNSTAGE_ALL), Side::Bottom, keymap, when_ctx);
                                if unstage_all_r.clicked() {
                                    action = ScmAction::UnstageAll;
                                }
                            });
                        if hdr_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if hdr_resp.clicked() && action == ScmAction::None {
                            self.staged_expanded = !self.staged_expanded;
                        }

                        if self.staged_expanded {
                            for (idx, entry) in snap.staged.iter().enumerate() {
                                let row_act = render_scm_file_row(
                                    ui,
                                    10_000 + idx as u64,
                                    entry,
                                    true,
                                    fg,
                                    muted,
                                    hover_bg,
                                    theme.is_dark,
                                    icons,
                                    icon_bitmaps,
                                    font_kinds,
                                    keymap,
                                    when_ctx,
                                    extensions,
                                );
                                if row_act != ScmAction::None {
                                    action = row_act;
                                }
                            }
                        }
                    }

                    // Working-tree Changes group
                    let (_, ch_hdr_resp) = ui
                        .container(
                            Style::row()
                                .w_fill()
                                .h(22)
                                .px(2)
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
                                    if self.changes_expanded {
                                        "chevron-down"
                                    } else {
                                        "chevron-right"
                                    },
                                    if self.changes_expanded { "▾" } else { "▸" },
                                    12.0,
                                    muted,
                                );
                                ui.text(self.changes_header.as_str())
                                    .text_size(11)
                                    .font_semibold()
                                    .text_color(fg);
                            });
                            if !snap.working_tree.is_empty() {
                                let (_, stage_all_r) = ui
                                    .container(Style::row().size(20, 18).rounded(3).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui, icons, font_kinds, "add", "+", 13.0, fg,
                                        );
                                    });
                                if stage_all_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                workbench_tooltip(ui, &stage_all_r, "Stage All Changes", Some(CommandId::GIT_STAGE_ALL), Side::Bottom, keymap, when_ctx);
                                if stage_all_r.clicked() {
                                    action = ScmAction::StageAll;
                                }
                            }
                        });
                    if ch_hdr_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if ch_hdr_resp.clicked() && action == ScmAction::None {
                        self.changes_expanded = !self.changes_expanded;
                    }

                    if self.changes_expanded {
                        for (idx, entry) in snap.working_tree.iter().enumerate() {
                            let row_act = render_scm_file_row(
                                ui,
                                20_000 + idx as u64,
                                entry,
                                false,
                                fg,
                                muted,
                                hover_bg,
                                theme.is_dark,
                                icons,
                                icon_bitmaps,
                                font_kinds,
                                keymap,
                                when_ctx,
                                extensions,
                            );
                            if row_act != ScmAction::None {
                                action = row_act;
                            }
                        }
                    }
                });
            });
        });

        self.commit_input_focused = commit_focused;
        action
    }
}

#[allow(clippy::too_many_arguments)]
fn render_scm_file_row(
    ui: &mut Ui<'_>,
    key_id: u64,
    entry: &ScmFileEntry,
    staged: bool,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    is_dark: bool,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
) -> ScmAction {
    let mut act = ScmAction::None;
    let file_name = entry
        .rel_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let (badge, badge_color) = scm_status_badge(entry.status, is_dark);
    let lang = LanguageId::from_path(&entry.rel_path);
    let file_icon = file_icon_for_path(icons, &entry.rel_path, lang);

    let (_, row_resp) = ui.key(key_id, |ui| {
        ui.container(
            Style::row()
                .w_fill()
                .h(22)
                .pl(12)
                .pr(4)
                .gap(4)
                .items_center()
                .justify_between()
                .bg(transparent()),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.container(Style::row().w_fill().gap(5).items_center().overflow_hidden())
                .children(|ui| {
                    render_resolved_icon(ui, file_icon, font_kinds, icon_bitmaps, 14.0);
                    ui.text(file_name)
                        .text_sm()
                        .truncate()
                        .w_fill()
                        .text_color(fg);
                });

            ui.row().gap(2).items_center().children(|ui| {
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
    if row_resp.clicked() && act == ScmAction::None {
        act = ScmAction::OpenDiff {
            rel_path: entry.rel_path.clone(),
            staged,
        };
    }
    match render_scm_row_menu(ui, &row_resp, staged, keymap, when_ctx, extensions) {
        ScmRowContextAction::None => {}
        ScmRowContextAction::OpenChanges => {
            act = ScmAction::OpenDiff { rel_path: entry.rel_path.clone(), staged };
        }
        ScmRowContextAction::OpenFile => act = ScmAction::OpenFile(entry.rel_path.clone()),
        ScmRowContextAction::Stage => act = ScmAction::StageFile(entry.rel_path.clone()),
        ScmRowContextAction::Unstage => act = ScmAction::UnstageFile(entry.rel_path.clone()),
        ScmRowContextAction::Discard => act = ScmAction::RequestDiscard(entry.rel_path.clone()),
        ScmRowContextAction::ExtensionCommand(cmd) => act = ScmAction::ExtensionCommand(cmd),
    }

    act
}

fn scm_status_badge(status: GitFileStatus, is_dark: bool) -> (&'static str, Color) {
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
