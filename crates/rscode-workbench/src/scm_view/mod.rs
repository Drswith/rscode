//! Source Control sidebar viewlet (`Ctrl+Shift+G`), commit input, staged/changes groups,
//! discard confirmation prompt, and multi-repository `SOURCE CONTROL PROVIDERS` view
//! (`M5-AC3`, `ADR-0005` Decision G / `DRS-330`, `ADR-0009` Decision D / `DRS-350`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/scm/browser/scmViewPane.ts`.

mod providers;
mod repo_section;

use std::collections::HashMap;
use std::path::PathBuf;

use cpui::{Color, CursorIcon, Key, Side, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{
    CommandId, GitFileStatus, GitScmSnapshot, KeychordMachine, RootId, WhenContext,
};

use crate::extensions::ExtensionsState;
use crate::tooltip::workbench_tooltip;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

pub use providers::ScmRepoEntry;
use providers::render_providers_overview;
use repo_section::{render_repo_section, render_scm_file_row};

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
    /// Commit staged changes in a specific multi-root repository.
    CommitRepo(RootId),
    /// Refresh a specific multi-root repository.
    RefreshRepo(RootId),
    /// Stage all working-tree changes in a specific multi-root repository.
    StageAllRepo(RootId),
    /// Unstage all staged changes in a specific multi-root repository.
    UnstageAllRepo(RootId),
    /// Stage one file in a specific multi-root repository.
    StageFileRepo {
        /// Owning workspace root.
        root_id: RootId,
        /// Repository-relative file path.
        rel_path: PathBuf,
    },
    /// Unstage one file in a specific multi-root repository.
    UnstageFileRepo {
        /// Owning workspace root.
        root_id: RootId,
        /// Repository-relative file path.
        rel_path: PathBuf,
    },
    /// Open a diff tab for a file in a specific multi-root repository.
    OpenDiffRepo {
        /// Owning workspace root.
        root_id: RootId,
        /// Repository-relative file path.
        rel_path: PathBuf,
        /// `true` for `HEAD` vs Index; `false` for `HEAD` vs Working Tree.
        staged: bool,
    },
    /// Open the working-tree file in a specific multi-root repository.
    OpenFileRepo {
        /// Owning workspace root.
        root_id: RootId,
        /// Repository-relative file path.
        rel_path: PathBuf,
    },
}

/// Persistent UI state for the `ActivityView::SourceControl` sidebar.
#[derive(Debug)]
pub struct ScmViewState {
    /// Multi-line commit message input text (single-repo mode).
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
    /// Latest SCM snapshot received from `GitScmWorker` (single-repo mode).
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
    /// Pre-formatted staged count badge string (zero steady-frame alloc).
    staged_count_str: String,
    /// Pre-formatted working-tree count badge string (zero steady-frame alloc).
    changes_count_str: String,
    /// Pre-formatted discard confirmation message for `pending_discard`.
    pending_discard_prompt: String,
    /// Whether `resolve_git_dir` confirmed this workspace belongs to a Git repository.
    /// Set synchronously on workspace open (zero subprocess) so SCM never flashes
    /// `"No Git repository open."` while the first async `git` snapshot is in flight.
    pub has_git_repo: bool,
    /// Whether `resolve_git_dir` has already been probed for the current workspace.
    pub(crate) git_probed: bool,
    /// Whether changes are displayed in Tree mode (`true`) vs flat List mode (`false`).
    pub view_as_tree: bool,
    /// Per-repository state entries populated in multi-root workspaces (`>= 2` Git repos).
    pub repo_entries: Vec<ScmRepoEntry>,
    /// Currently selected repository in `SOURCE CONTROL PROVIDERS`.
    pub selected_repo: Option<RootId>,
    /// Whether the `SOURCE CONTROL PROVIDERS` overview section is expanded.
    pub providers_expanded: bool,
    /// Row key currently selected/focused in Source Control for 3-state focus rendering.
    pub focused_row_key: Option<u64>,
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
            staged_count_str: "0".to_owned(),
            changes_count_str: "0".to_owned(),
            pending_discard_prompt: String::new(),
            has_git_repo: false,
            git_probed: false,
            view_as_tree: false,
            repo_entries: Vec::new(),
            selected_repo: None,
            providers_expanded: true,
            focused_row_key: None,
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
        self.staged_count_str.clear();
        self.changes_count_str.clear();
        {
            use std::fmt::Write as _;
            let _ = write!(&mut self.staged_header, "Staged Changes ({staged_len})");
            let _ = write!(&mut self.changes_header, "Changes ({wt_len})");
            let _ = write!(&mut self.staged_count_str, "{staged_len}");
            let _ = write!(&mut self.changes_count_str, "{wt_len}");
        }

        self.status_branch_label.clear();
        if let Some(branch) = &snap.branch {
            self.status_branch_label.push_str(branch);
        } else {
            self.status_branch_label.push_str("DETACHED");
        }
        if snap.ahead > 0 || snap.behind > 0 {
            use std::fmt::Write as _;
            let _ = write!(
                &mut self.status_branch_label,
                " ↑{} ↓{}",
                snap.ahead, snap.behind
            );
        }

        if let Some(pending) = &self.pending_discard
            && !snap.working_tree.iter().any(|e| &e.rel_path == pending)
        {
            self.pending_discard = None;
            self.pending_discard_prompt.clear();
        }

        self.has_git_repo = true;
        self.snapshot = Some(snap);
    }

    /// Synchronizes cached multi-repo SCM entries and updates the aggregate Activity Bar badge.
    pub fn sync_multi_repos(&mut self, incoming: Vec<(RootId, String, Option<GitScmSnapshot>)>) {
        let mut next = Vec::with_capacity(incoming.len());
        let mut total = 0_usize;
        for (root_id, display_name, snap) in incoming {
            let mut entry = if let Some(pos) =
                self.repo_entries.iter().position(|e| e.root_id == root_id)
            {
                self.repo_entries.remove(pos)
            } else {
                ScmRepoEntry::new(root_id, display_name.clone())
            };
            entry.display_name = display_name;
            if let Some(s) = snap {
                entry.set_snapshot(s);
            }
            total += entry.change_count();
            next.push(entry);
        }
        self.repo_entries = next;
        if let Some(sel) = self.selected_repo
            && !self.repo_entries.iter().any(|e| e.root_id == sel)
        {
            self.selected_repo = self.repo_entries.first().map(|e| e.root_id);
        } else if self.selected_repo.is_none() {
            self.selected_repo = self.repo_entries.first().map(|e| e.root_id);
        }

        if self.repo_entries.len() >= 2 {
            self.uncommitted_count = total;
            self.uncommitted_count_str.clear();
            if total > 0 {
                use std::fmt::Write as _;
                let _ = write!(&mut self.uncommitted_count_str, "{total}");
            }
        }
    }

    /// Returns `true` when multi-repo SCM mode is active (`>= 2` Git repositories).
    #[must_use]
    pub fn is_multi_repo(&self) -> bool {
        self.repo_entries.len() >= 2
    }

    /// Clears the stored SCM snapshot (e.g. when switching to a non-Git workspace).
    pub fn clear_snapshot(&mut self) {
        self.snapshot = None;
        self.uncommitted_count = 0;
        self.uncommitted_count_str.clear();
        self.status_branch_label.clear();
        self.staged_header = "Staged Changes (0)".to_owned();
        self.changes_header = "Changes (0)".to_owned();
        self.staged_count_str = "0".to_owned();
        self.changes_count_str = "0".to_owned();
        self.has_git_repo = false;
        self.git_probed = false;
        self.pending_discard = None;
        self.pending_discard_prompt.clear();
        self.error_message = None;
        self.status_message = None;
    }

    /// Returns `true` when the active workspace is known to be a Git repository
    /// (either via synchronous `resolve_git_dir` check or a received snapshot).
    #[must_use]
    pub fn has_git_repo(&self) -> bool {
        self.has_git_repo || self.snapshot.is_some()
    }

    /// Sets the synchronous `resolve_git_dir` detection flag for the active workspace.
    pub fn set_has_git_repo(&mut self, has: bool) {
        self.has_git_repo = has;
    }

    /// Returns normalized `[0.0, 1.0)` progress bar offset from `elapsed` (`ui.elapsed()`).
    /// Zero `Instant::now()` usage per deterministic frame rules.
    #[must_use]
    pub fn loading_bar_phase(elapsed: std::time::Duration) -> f32 {
        let cycle_ms = (elapsed.as_millis() % 1400) as f32;
        cycle_ms / 1400.0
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
        nls: &rscode_workspace::nls::NlsCatalog,
    ) -> ScmAction {
        if self.repo_entries.len() >= 2 {
            return self.render_multi_repo(
                ui,
                theme,
                icons,
                icon_bitmaps,
                font_kinds,
                keymap,
                when_ctx,
                extensions,
                nls,
            );
        }
        self.render_single_repo(
            ui,
            theme,
            icons,
            icon_bitmaps,
            font_kinds,
            keymap,
            when_ctx,
            extensions,
            nls,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_multi_repo(
        &mut self,
        ui: &mut Ui<'_>,
        theme: &ThemePackage,
        icons: &VsCodeIconTheme,
        icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
        font_kinds: WorkbenchFontKinds,
        keymap: &KeychordMachine,
        when_ctx: WhenContext,
        extensions: Option<&ExtensionsState>,
        nls: &rscode_workspace::nls::NlsCatalog,
    ) -> ScmAction {
        let colors = &theme.colors;
        let fg = to_cpui_color(colors.side_bar_fg);
        let muted = to_cpui_color(colors.tab_inactive_fg);
        let hover_bg = to_cpui_color(colors.list_hover_bg);
        let active_bg = to_cpui_color(colors.list_active_selection_bg);
        let accent_bg = to_cpui_color(colors.activity_bar_active_border);

        let mut action = ScmAction::None;
        let mut commit_focused = false;

        ui.column().fill().gap(4).children(|ui| {
            // Providers overview (`SOURCE CONTROL PROVIDERS`).
            let clicked_repo = render_providers_overview(
                ui,
                &self.repo_entries,
                self.selected_repo,
                &mut self.providers_expanded,
                fg,
                muted,
                hover_bg,
                active_bg,
                icons,
                font_kinds,
            );
            if let Some(root_id) = clicked_repo {
                self.selected_repo = Some(root_id);
                if let Some(entry) = self.repo_entries.iter_mut().find(|e| e.root_id == root_id) {
                    entry.expanded = true;
                }
            }

            // Per-repo collapsible sections.
            let list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);
            let mut focused_row_key = self.focused_row_key;
            crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                ui.column().w_fill().px(4).gap(6).children(|ui| {
                    for entry in &mut self.repo_entries {
                        let (repo_act, focused) = render_repo_section(
                            ui,
                            entry,
                            fg,
                            muted,
                            hover_bg,
                            accent_bg,
                            list_colors,
                            &mut focused_row_key,
                            theme.is_dark,
                            icons,
                            icon_bitmaps,
                            font_kinds,
                            keymap,
                            when_ctx,
                            extensions,
                            nls,
                        );
                        if focused {
                            commit_focused = true;
                        }
                        if repo_act != ScmAction::None {
                            action = repo_act;
                        }
                    }
                });
            });
            self.focused_row_key = focused_row_key;
        });

        self.commit_input_focused = commit_focused;
        action
    }

    #[allow(clippy::too_many_arguments)]
    fn render_single_repo(
        &mut self,
        ui: &mut Ui<'_>,
        theme: &ThemePackage,
        icons: &VsCodeIconTheme,
        icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
        font_kinds: WorkbenchFontKinds,
        keymap: &KeychordMachine,
        when_ctx: WhenContext,
        extensions: Option<&ExtensionsState>,
        nls: &rscode_workspace::nls::NlsCatalog,
    ) -> ScmAction {
        let colors = &theme.colors;
        let fg = to_cpui_color(colors.side_bar_fg);
        let muted = to_cpui_color(colors.tab_inactive_fg);
        let hover_bg = to_cpui_color(colors.list_hover_bg);
        let err_fg = to_cpui_color(colors.editor_error_fg);
        let err_bg = err_fg.alpha(0.14);
        let warn_fg = to_cpui_color(colors.editor_warning_fg);
        let warn_bg = warn_fg.alpha(0.14);
        let accent_bg = to_cpui_color(colors.button.background);
        let accent_hover_bg = to_cpui_color(colors.button.hover_background);
        let accent_fg = to_cpui_color(colors.button.foreground);
        let is_loading = self.has_git_repo && self.snapshot.is_none();
        let loading_phase = is_loading.then(|| Self::loading_bar_phase(ui.elapsed()));

        let mut action = ScmAction::None;
        let mut commit_focused = false;

        ui.column().fill().gap(4).children(|ui| {
            // Top 2px indeterminate progress bar while awaiting first async Git snapshot.
            if let Some(phase) = loading_phase {
                ui.container(Style::row().w_fill().h(2).overflow_hidden().bg(hover_bg))
                    .children(|ui| {
                        let left_pct = (phase * 100.0).min(70.0);
                        ui.container(
                            Style::row()
                                .absolute()
                                .left(left_pct * 2.6)
                                .top(0.0)
                                .w(72.0)
                                .h(2.0)
                                .bg(accent_bg),
                        )
                        .children(|_| {});
                    });
                ui.request_repaint();
            }

            if !self.has_git_repo && self.snapshot.is_none() {
                ui.column().fill().px(12).pt(8).gap(6).children(|ui| {
                    ui.text("No Git repository open.")
                        .text_size(11)
                        .text_color(muted);
                });
                return;
            }

            ui.column().fill().gap(6).children(|ui| {
                ui.column().w_fill().px(12).pt(8).gap(6).children(|ui| {
                    let focus_commit = self.focus_commit_pending;
                    self.focus_commit_pending = false;
                    let msg_resp = crate::vsc_ui::VscTextInput::show_multiline(
                        ui,
                        &mut self.commit_message,
                        "Message (Cmd+Enter to commit)",
                        3,
                        focus_commit,
                    )
                    .response;
                    if msg_resp.focused() {
                        commit_focused = true;
                        if ui.input().command && ui.take_key(Key::Enter) {
                            action = ScmAction::Commit;
                        }
                    }

                    // Split `[Commit | ▾]` primary button aligned with `scmViewPane.ts`.
                    let split_act = render_split_commit_button(
                        ui,
                        icons,
                        font_kinds,
                        accent_bg,
                        accent_hover_bg,
                        accent_fg,
                        keymap,
                        when_ctx,
                    );
                    if split_act != ScmAction::None {
                        action = split_act;
                    }

                    if let Some(err) = &self.error_message {
                        ui.container(Style::row().w_fill().px(8).py(6).rounded(3).bg(err_bg).border(1, err_fg.alpha(0.45))).children(|ui| {
                            ui.text(err.as_str()).text_size(11).truncate().w_fill().text_color(err_fg);
                        });
                    } else if let Some(status) = &self.status_message {
                        ui.text(status.as_str()).text_size(11).truncate().w_fill().text_color(muted);
                    }

                    if let Some(pending_path) = self.pending_discard.clone() {
                        ui.container(Style::column().w_fill().p(8).gap(6).rounded(4).bg(warn_bg).border(1, warn_fg.alpha(0.55))).children(|ui| {
                            ui.text(self.pending_discard_prompt.as_str()).text_size(11).font_semibold().truncate().w_fill().text_color(fg);
                            ui.row().w_fill().gap(6).justify_end().children(|ui| {
                                use crate::vsc_ui::{VscButton, VscButtonKind};
                                if VscButton::show(ui, "Cancel", VscButtonKind::Secondary, true).clicked() { action = ScmAction::CancelDiscard; }
                                if VscButton::show(ui, "Discard", VscButtonKind::Danger, true).clicked() { action = ScmAction::ConfirmDiscard(pending_path); }
                            });
                        });
                    }
                });

                let Some(snap) = &self.snapshot else {
                    return;
                };

                let list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);
                let mut focused_row_key = self.focused_row_key;
                let view_as_tree = self.view_as_tree;
                crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                    ui.column().w_fill().px(4).gap(4).children(|ui| {
                        if !snap.staged.is_empty() {
                            let (toggled, hdr_act) = repo_section::render_group_header(
                                ui, "Staged Changes", self.staged_count_str.as_str(), self.staged_expanded, true, true,
                                fg, muted, hover_bg, icons, font_kinds, keymap, when_ctx,
                            );
                            if toggled { self.staged_expanded = !self.staged_expanded; }
                            if hdr_act != ScmAction::None { action = hdr_act; }
                            if self.staged_expanded {
                                for (idx, entry) in snap.staged.iter().enumerate() {
                                    let row_act = render_scm_file_row(ui, 10_000 + idx as u64, entry, true, view_as_tree, fg, muted, hover_bg, list_colors, &mut focused_row_key, theme.is_dark, icons, icon_bitmaps, font_kinds, keymap, when_ctx, extensions, nls);
                                    if row_act != ScmAction::None { action = row_act; }
                                }
                            }
                        }

                        let (toggled, hdr_act) = repo_section::render_group_header(
                            ui, "Changes", self.changes_count_str.as_str(), self.changes_expanded, false, !snap.working_tree.is_empty(),
                            fg, muted, hover_bg, icons, font_kinds, keymap, when_ctx,
                        );
                        if toggled { self.changes_expanded = !self.changes_expanded; }
                        if hdr_act != ScmAction::None { action = hdr_act; }
                        if self.changes_expanded {
                            for (idx, entry) in snap.working_tree.iter().enumerate() {
                                let row_act = render_scm_file_row(ui, 20_000 + idx as u64, entry, false, view_as_tree, fg, muted, hover_bg, list_colors, &mut focused_row_key, theme.is_dark, icons, icon_bitmaps, font_kinds, keymap, when_ctx, extensions, nls);
                                if row_act != ScmAction::None { action = row_act; }
                            }
                        }
                    });
                });
                self.focused_row_key = focused_row_key;
            });
        });

        self.commit_input_focused = commit_focused;
        action
    }
}

#[allow(clippy::too_many_arguments)]
fn render_split_commit_button(
    ui: &mut Ui<'_>,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    btn_bg: Color,
    btn_hover_bg: Color,
    btn_fg: Color,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> ScmAction {
    let mut action = ScmAction::None;
    let mut menu_resp: Option<cpui::Response> = None;

    ui.container(Style::row().w_fill().h(26).rounded(4).bg(btn_bg).overflow_hidden().items_center())
        .children(|ui| {
            let (_, commit_btn) = ui
                .container(Style::row().fill().h_fill().center().gap(6))
                .hover(|s| s.bg(btn_hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, "check", "✓", 13.0, btn_fg);
                    ui.text("Commit").text_size(12).font_medium().text_color(btn_fg);
                });
            if commit_btn.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            workbench_tooltip(
                ui,
                &commit_btn,
                "Commit",
                Some(CommandId::GIT_COMMIT),
                Side::Bottom,
                keymap,
                when_ctx,
            );
            if commit_btn.clicked() {
                action = ScmAction::Commit;
            }

            ui.container(Style::row().w(1).h_fill().bg(btn_fg.alpha(0.24)))
                .children(|_| {});

            let (_, drop_btn) = ui
                .container(Style::row().w(24).h_fill().center())
                .hover(|s| s.bg(btn_hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, "chevron-down", "▾", 12.0, btn_fg);
                });
            if drop_btn.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            workbench_tooltip(
                ui,
                &drop_btn,
                "More Commit Actions...",
                None,
                Side::Bottom,
                keymap,
                when_ctx,
            );
            menu_resp = Some(drop_btn);
        });

    if let Some(resp) = &menu_resp {
        let mut routes: [(usize, ScmAction); 4] = [
            (0, ScmAction::None),
            (0, ScmAction::None),
            (0, ScmAction::None),
            (0, ScmAction::None),
        ];
        let chosen = crate::vsc_ui::vsc_dropdown_menu(ui, resp, |menu| {
            routes[0] = (menu.item("Commit").id(), ScmAction::Commit);
            routes[1] = (menu.item("Stage All Changes").id(), ScmAction::StageAll);
            routes[2] = (menu.item("Unstage All Changes").id(), ScmAction::UnstageAll);
            menu.separator();
            routes[3] = (menu.item("Refresh").id(), ScmAction::Refresh);
        });
        if let Some(id) = chosen {
            for (rid, ract) in routes {
                if rid == id {
                    action = ract;
                    break;
                }
            }
        }
    }

    action
}
