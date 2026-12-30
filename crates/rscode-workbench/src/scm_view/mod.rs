//! Source Control sidebar viewlet (`Ctrl+Shift+G`), commit input, staged/changes groups,
//! discard confirmation prompt, and multi-repository `SOURCE CONTROL PROVIDERS` view
//! (`M5-AC3`, `ADR-0005` Decision G / `DRS-330`, `ADR-0009` Decision D / `DRS-350`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/scm/browser/scmViewPane.ts`.

mod actions;
mod commit_form;
mod graph;
mod history_hover;
mod providers;
mod reveal;
mod repo_section;
mod sort;
pub(crate) use sort::tooltip as git_status_tooltip;

pub use graph::{ScmGraphGeom, begin_scm_graph_geom_capture, take_scm_graph_geom_capture};

use std::collections::HashMap;
use std::path::PathBuf;

use cpui::Ui;
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{GitFileStatus, GitScmSnapshot, KeychordMachine, RootId, WhenContext};

use crate::extensions::ExtensionsState;
use crate::{WorkbenchFontKinds, to_cpui_color};

// .scm-view .monaco-tl-contents > div in scm.css:21 and modernUI/padding.css:318.
fn tree_content_inset() -> i32 {
    if crate::vsc_ui::VscPalette::current().modern_ui { 4 } else { 12 }
}

pub use providers::ScmRepoEntry;
use providers::render_providers_overview;
use repo_section::render_repo_section;

/// Actions emitted by the Source Control sidebar viewlet during `App::ui()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScmAction {
    /// No user action this frame.
    None,
    /// Review the HEAD version in the read-only Git history viewer.
    OpenHead(PathBuf),
    /// Show an ignore rule for review before adding it to the root .gitignore.
    Ignore(PathBuf),
    /// Reveal a working tree resource without opening it.
    RevealInExplorer(PathBuf),
    /// Reveal a working tree resource in Finder.
    RevealInFinder(PathBuf),
    /// Commit staged changes using `commit_message`.
    Commit,
    /// Trigger an asynchronous `GitScmWorker` refresh.
    Refresh,
    /// Open the local branch picker for the workspace repository.
    Checkout,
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
    /// Select/toggle a commit row in the SCM `Graph` view and load its changed files off-thread.
    SelectCommit(String),
    /// Open a read-only diff tab comparing `<commit_hash>^:<rel_path>` vs `<commit_hash>:<rel_path>`.
    OpenCommitDiff {
        /// Full commit SHA.
        commit_hash: String,
        /// Repository-relative file path.
        rel_path: PathBuf,
    },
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
    /// Outer bounds of the single-repository commit message field.
    pub commit_input_rect: Option<cpui::Rect>,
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
    /// Latest precomputed commit-history swimlane snapshot from `GitScmWorker`.
    history: Option<rscode_workspace::GitHistorySnapshot>,
    /// Currently selected commit SHA in the SCM `Graph` pane.
    selected_commit_hash: Option<String>,
    /// Loaded changed-file details for `selected_commit_hash`.
    selected_commit_details: Option<rscode_workspace::GitCommitDetails>,
    /// Cached uncommitted count (`staged.len() + working_tree.len()`).
    uncommitted_count: usize,
    /// Pre-formatted Activity Bar badge count (zero steady-frame alloc).
    uncommitted_count_str: String,
    /// Pre-formatted Status Bar branch + ahead/behind string (zero steady-frame alloc).
    status_branch_label: String,
    head_label: String,
    pub(crate) has_conflicts: bool,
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
    /// Pre-formatted `Message (⌘Enter to commit on "<branch>")` placeholder (zero steady-frame alloc).
    pub(crate) commit_placeholder: String,
    /// Whether `resolve_git_dir` confirmed this workspace belongs to a Git repository.
    /// Set synchronously on workspace open (zero subprocess) so SCM never flashes
    /// `"No Git repository open."` while the first async `git` snapshot is in flight.
    pub has_git_repo: bool,
    /// Whether `resolve_git_dir` has already been probed for the current workspace.
    pub(crate) git_probed: bool,
    /// Whether changes are displayed in Tree mode (`true`) vs flat List mode (`false`).
    pub view_as_tree: bool,
    sort: sort::Order,
    pub(crate) always_show_actions: bool,
    /// Per-repository state entries populated in multi-root workspaces (`>= 2` Git repos).
    pub repo_entries: Vec<ScmRepoEntry>,
    /// Currently selected repository in `SOURCE CONTROL PROVIDERS`.
    pub selected_repo: Option<RootId>,
    /// Whether the `SOURCE CONTROL PROVIDERS` overview section is expanded.
    pub providers_expanded: bool,
    /// Row key currently selected/focused in Source Control for 3-state focus rendering.
    pub focused_row_key: Option<u64>,
    panes: crate::vsc_ui::VscPaneStackState,
    pub(crate) git_provider_active: bool,
    pub(crate) checkout_available: bool,
    pub(crate) branch_has_upstream: Option<bool>,
    pane_expanded: [bool; 2],
    pane_weights: [f32; 2],
    last_editor: Option<u64>,
    pub(crate) sidebar_active: bool,
    mouse_focus: bool,
    focus_only: bool,
}

impl Default for ScmViewState {
    fn default() -> Self {
        Self {
            commit_input_rect: None,
            commit_message: String::new(),
            staged_expanded: true,
            changes_expanded: true,
            pending_discard: None,
            error_message: None,
            status_message: None,
            commit_input_focused: false,
            focus_commit_pending: false,
            snapshot: None,
            history: None,
            selected_commit_hash: None,
            selected_commit_details: None,
            uncommitted_count: 0,
            uncommitted_count_str: String::new(),
            status_branch_label: String::new(),
            head_label: String::new(),
            has_conflicts: false,
            staged_header: "Staged Changes (0)".to_owned(),
            changes_header: "Changes (0)".to_owned(),
            staged_count_str: "0".to_owned(),
            changes_count_str: "0".to_owned(),
            pending_discard_prompt: String::new(),
            commit_placeholder: "Message (⌘Enter to commit)".to_owned(),
            has_git_repo: false,
            git_probed: false,
            view_as_tree: false,
            sort: sort::Order::Path,
            always_show_actions: false,
            repo_entries: Vec::new(),
            selected_repo: None,
            providers_expanded: true,
            focused_row_key: None,
            panes: Default::default(),
            git_provider_active: false,
            checkout_available: false,
            branch_has_upstream: None,
            pane_expanded: [true; 2],
            pane_weights: [40.0; 2],
            last_editor: None,
            sidebar_active: false,
            mouse_focus: false,
            focus_only: false,
        }
    }
}

impl ScmViewState {
    /// Installs a fresh [`GitScmSnapshot`] and updates all cached display strings once.
    pub fn set_snapshot(&mut self, mut snap: GitScmSnapshot) {
        self.sort.apply(&mut snap, self.view_as_tree);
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
        self.commit_placeholder.clear();
        if let Some(branch) = &snap.branch {
            self.status_branch_label.push_str(branch);
            use std::fmt::Write as _;
            let _ = write!(
                &mut self.commit_placeholder,
                "Message (⌘Enter to commit on \"{branch}\")"
            );
        } else {
            self.status_branch_label.push_str("DETACHED");
            self.commit_placeholder.push_str("Message (⌘Enter to commit)");
        }
        // extensions/git/src/repository.ts headLabel. Keep picker identities undecorated.
        self.head_label.clone_from(&self.status_branch_label);
        if snap.working_tree.iter().any(|e| e.status != GitFileStatus::Conflicted) {
            self.head_label.push('*');
        }
        if staged_len != 0 {
            self.head_label.push('+');
        }
        self.has_conflicts = snap.working_tree.iter().any(|e| e.status == GitFileStatus::Conflicted);
        if self.has_conflicts {
            self.head_label.push('!');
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
        self.remap_focus(&snap);
        self.snapshot = Some(snap);
    }

    /// Synchronizes cached multi-repo SCM entries and updates the aggregate Activity Bar badge.
    pub fn sync_multi_repos(&mut self, incoming: Vec<(RootId, String, Option<GitScmSnapshot>)>) {
        let mut next = Vec::with_capacity(incoming.len());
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

        self.update_repo_badge();
    }

    pub(crate) fn update_repo_snapshots<'a>(
        &mut self,
        changed: impl Iterator<Item = (RootId, &'a GitScmSnapshot)>,
    ) {
        for (id, snapshot) in changed {
            if let Some(entry) = self.repo_entries.iter_mut().find(|e| e.root_id == id)
                && entry.snapshot.as_ref() != Some(snapshot)
            {
                entry.set_snapshot(snapshot.clone());
            }
        }
        self.update_repo_badge();
    }

    fn update_repo_badge(&mut self) {
        if self.is_multi_repo() {
            let total = self.repo_entries.iter().map(ScmRepoEntry::change_count).sum();
            if self.uncommitted_count == total {
                return;
            }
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
        self.history = None;
        self.selected_commit_hash = None;
        self.selected_commit_details = None;
        self.last_editor = None;
        self.focused_row_key = None;
        self.uncommitted_count = 0;
        self.uncommitted_count_str.clear();
        self.status_branch_label.clear();
        self.commit_placeholder = "Message (⌘Enter to commit)".to_owned();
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

    /// Installs a fresh precomputed commit-history swimlane snapshot from `GitScmWorker`.
    pub fn set_history(&mut self, history: rscode_workspace::GitHistorySnapshot) {
        self.history = Some(history);
    }

    /// Returns the latest [`rscode_workspace::GitHistorySnapshot`], if available.
    #[must_use]
    pub fn history(&self) -> Option<&rscode_workspace::GitHistorySnapshot> {
        self.history.as_ref()
    }

    /// Toggles selection of commit `hash` in the SCM `Graph` pane.
    /// Returns `true` if the worker should load details for `hash`.
    pub fn toggle_selected_commit(&mut self, hash: String) -> bool {
        if self.selected_commit_hash.as_deref() == Some(hash.as_str()) {
            self.selected_commit_hash = None;
            self.selected_commit_details = None;
            false
        } else {
            self.selected_commit_hash = Some(hash);
            self.selected_commit_details = None;
            true
        }
    }

    /// Returns the currently selected commit SHA in the `Graph` pane.
    #[must_use]
    pub fn selected_commit_hash(&self) -> Option<&str> {
        self.selected_commit_hash.as_deref()
    }

    /// Installs commit details if they match the currently selected commit SHA.
    pub fn set_commit_details(&mut self, details: rscode_workspace::GitCommitDetails) {
        if self.selected_commit_hash.as_deref() == Some(details.hash.as_str()) {
            self.selected_commit_details = Some(details);
        }
    }

    /// Returns loaded details for the selected commit, if any.
    #[must_use]
    pub fn selected_commit_details(&self) -> Option<&rscode_workspace::GitCommitDetails> {
        self.selected_commit_details.as_ref()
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

    pub(crate) fn head_label(&self) -> Option<&str> {
        self.status_branch_label().map(|_| self.head_label.as_str())
    }

    /// Updates the displayed branch label immediately after a Status Bar checkout.
    pub fn set_status_branch_label(&mut self, branch: &str) {
        self.status_branch_label.clear();
        self.status_branch_label.push_str(branch);
        self.head_label.clone_from(&self.status_branch_label);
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
        commit_form::render_single_repo(
            self,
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
                            self.always_show_actions,
                            fg,
                            muted,
                            hover_bg,
                            list_colors,
                            &mut focused_row_key,
                            theme,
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
}

// codiconsLibrary.ts U+EA7C. At 1x, sample each quadrant of the three
// codicon.ttf dots on a 2×2 grid to avoid the text renderer's contrast boost.
fn render_toolbar_more(ui: &mut Ui<'_>, icons: &VsCodeIconTheme, fonts: WorkbenchFontKinds, fg: cpui::Color) {
    if ui.scale_factor() != 1.0 {
        crate::render_codicon(ui, icons, fonts, "more", "⋯", 16.0, fg);
        return;
    }
    const UNIT: f32 = 16.0 / 300.0;
    let radius = 19.0 * UNIT;
    let samples = [0.25_f32, 0.75];
    let mut covered = 0;
    for x in samples {
        for y in samples {
            covered += u8::from(x * x + y * y <= radius * radius);
        }
    }
    let ink = fg.alpha(fg.a * f32::from(covered) / 4.0);
    ui.canvas(16, 16).pointer_events_none().paint(|p| {
        for x in [75.0, 150.0, 225.0] {
            p.rect(cpui::Rect::new(x * UNIT - 1.0, 7.0, 2.0, 2.0), ink);
        }
    });
}
