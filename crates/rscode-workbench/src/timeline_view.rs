//! Background `git log --follow` Timeline pane (`ADR-0005` Decision F, `DRS-328`).
//!
//! - Zero `git` subprocesses or disk I/O inside `App::ui()`: dedicated `std::thread` workers
//!   publish immutable snapshots over a bounded channel with `Waker::wake`.
//! - Strips Windows `\\?\` prefixes via `rscode_workspace::strip_windows_verbatim_prefix`.
//! - Clicking a commit row loads that revision's blob off-thread and opens a dual-pane Diff tab.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;

use cpui::{CursorIcon, Style, Ui};
use rscode_theme::{VsCodeIconTheme, WorkbenchColors};
use rscode_workspace::strip_windows_verbatim_prefix;

use crate::editor_groups::EditorGroup;
use crate::{WorkbenchApp, WorkbenchFontKinds, render_codicon, to_cpui_color};

const COMMIT_MARKER: &str = "__RSCODE_COMMIT__";
const TIMELINE_MAX_COMMITS: usize = 50;
const TIMELINE_ROW_HEIGHT: f32 = 22.0;

/// One parsed commit row emitted by `git log --follow`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineCommit {
    /// Full commit SHA.
    pub hash: String,
    /// Abbreviated commit SHA (7+ chars).
    pub short_hash: String,
    /// Commit author name.
    pub author: String,
    /// Relative commit date label (e.g. `"2 days ago"`).
    pub date_label: String,
    /// Single-line commit subject.
    pub subject: String,
    /// Repository-relative file path at this revision (handles `--follow` renames).
    pub rel_path_at_commit: String,
}

/// Event sent from background `git` Timeline worker threads to the UI thread.
#[derive(Clone, Debug)]
pub enum TimelineEvent {
    /// Completed `git log --follow` history fetch for `rel_path`.
    History {
        /// Monotonic request ID used to drop stale responses.
        request_id: u64,
        /// Target workspace-relative file path.
        rel_path: PathBuf,
        /// Ordered newest-first commit entries.
        commits: Vec<TimelineCommit>,
        /// Optional diagnostic error string when `git` fails.
        error: Option<String>,
    },
    /// Completed `git show <hash>:<path>` blob fetch for diffing against working tree.
    Blob {
        /// Target workspace-relative file path.
        rel_path: PathBuf,
        /// Abbreviated commit SHA shown in diff title.
        short_hash: String,
        /// Commit subject shown in tooltip/breadcrumb.
        subject: String,
        /// Raw blob bytes at the selected revision.
        bytes: Vec<u8>,
        /// Optional diagnostic error string.
        error: Option<String>,
    },
}

/// Action emitted by rendering the `Timeline` pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineAction {
    /// No action this frame.
    None,
    /// Refresh commit history for the currently active file.
    Refresh,
    /// Open commit revision vs working tree in the Diff editor.
    OpenCommitDiff(usize),
}

/// Cached non-blocking state and bounded channel for the `Timeline` pane.
pub struct TimelineViewState {
    active_root: Option<PathBuf>,
    active_rel_path: Option<PathBuf>,
    loading: bool,
    commits: Vec<TimelineCommit>,
    error: Option<String>,
    next_request_id: u64,
    current_request_id: u64,
    tx: SyncSender<TimelineEvent>,
    rx: Receiver<TimelineEvent>,
    local_history: crate::local_history_ui::LocalHistoryUiState,
}

impl Default for TimelineViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl TimelineViewState {
    /// Creates an empty `TimelineViewState` backed by a bounded `sync_channel(16)`.
    #[must_use]
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel(16);
        Self {
            active_root: None,
            active_rel_path: None,
            loading: false,
            commits: Vec::new(),
            error: None,
            next_request_id: 1,
            current_request_id: 0,
            tx,
            rx,
            local_history: crate::local_history_ui::LocalHistoryUiState::new(),
        }
    }

    /// Returns a shared reference to the embedded `Local History` UI state.
    #[must_use]
    pub fn local_history(&self) -> &crate::local_history_ui::LocalHistoryUiState {
        &self.local_history
    }

    /// Returns a mutable reference to the embedded `Local History` UI state.
    pub fn local_history_mut(&mut self) -> &mut crate::local_history_ui::LocalHistoryUiState {
        &mut self.local_history
    }

    /// Returns cached commit entries without blocking or allocating.
    #[must_use]
    pub fn commits(&self) -> &[TimelineCommit] {
        &self.commits
    }

    /// Returns `true` while a background `git log --follow` request is in flight.
    #[must_use]
    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// Returns the last error reported by the background `git` worker, if any.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Returns the workspace-relative file currently displayed or requested.
    #[must_use]
    pub fn active_rel_path(&self) -> Option<&Path> {
        self.active_rel_path.as_deref()
    }

    /// Triggers a background `git log --follow` if `(root, rel_path)` changed or `force == true`.
    pub fn ensure_history(
        &mut self,
        root: &Path,
        rel_path: &Path,
        force: bool,
        wake: impl FnOnce() -> Box<dyn Fn() + Send + Sync>,
    ) {
        if !force
            && self.active_root.as_deref() == Some(root)
            && self.active_rel_path.as_deref() == Some(rel_path)
        {
            return;
        }
        if self.active_root.as_deref() != Some(root) || self.active_rel_path.as_deref() != Some(rel_path) {
            self.commits.clear();
        }
        self.active_root = Some(root.to_path_buf());
        self.active_rel_path = Some(rel_path.to_path_buf());
        self.loading = true;
        self.error = None;
        let req_id = self.next_request_id;
        self.next_request_id = self.next_request_id.wrapping_add(1);
        self.current_request_id = req_id;
        let tx = self.tx.clone();
        let clean_root = strip_windows_verbatim_prefix(root);
        let clean_rel = strip_windows_verbatim_prefix(rel_path);
        let rel_owned = rel_path.to_path_buf();
        let wake_cb = wake();
        let _ = thread::Builder::new().name("rscode-git-timeline".to_owned()).spawn(move || {
            let (commits, error) = run_git_log_follow(&clean_root, &clean_rel);
            let _ = tx.try_send(TimelineEvent::History { request_id: req_id, rel_path: rel_owned, commits, error });
            wake_cb();
        });
    }

    /// Spawns a background `git show <hash>:<path>` to open a commit vs working-tree diff.
    pub fn spawn_load_blob(&self, commit_idx: usize, wake: Box<dyn Fn() + Send + Sync>) {
        let (Some(root), Some(rel_path), Some(commit)) = (
            self.active_root.clone(),
            self.active_rel_path.clone(),
            self.commits.get(commit_idx).cloned(),
        ) else {
            return;
        };
        let tx = self.tx.clone();
        let clean_root = strip_windows_verbatim_prefix(&root);
        let _ = thread::Builder::new().name("rscode-git-timeline-blob".to_owned()).spawn(move || {
            let spec = format!("{}:{}", commit.hash, commit.rel_path_at_commit);
            let (bytes, error) = match Command::new("git").args(["show", &spec]).current_dir(&clean_root).output() {
                Ok(out) if out.status.success() => (out.stdout, None),
                Ok(out) => {
                    let msg = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                    (Vec::new(), Some(if msg.is_empty() { format!("Failed to read revision {spec}") } else { msg }))
                }
                Err(e) => (Vec::new(), Some(format!("git show failed: {e}"))),
            };
            let _ = tx.try_send(TimelineEvent::Blob { rel_path, short_hash: commit.short_hash, subject: commit.subject, bytes, error });
            wake();
        });
    }

    /// Non-blocking drain of completed background events.
    pub fn drain_events(&mut self, out: &mut Vec<TimelineEvent>) {
        out.clear();
        while let Ok(evt) = self.rx.try_recv() {
            match &evt {
                TimelineEvent::History { request_id, commits, error, .. } => {
                    if *request_id == self.current_request_id {
                        self.commits = commits.clone();
                        self.error = error.clone();
                        self.loading = false;
                    }
                }
                TimelineEvent::Blob { .. } => out.push(evt),
            }
        }
    }
}

/// Builds the argument list passed to `git log --follow` (with Windows `\\?\` prefix stripped).
#[must_use]
pub fn build_git_log_follow_args(rel_path: &Path) -> Vec<String> {
    let clean = strip_windows_verbatim_prefix(rel_path);
    let path_str = clean.to_string_lossy().replace('\\', "/");
    vec![
        "log".to_owned(),
        "--follow".to_owned(),
        "--name-only".to_owned(),
        "-n".to_owned(),
        TIMELINE_MAX_COMMITS.to_string(),
        format!("--pretty=format:{COMMIT_MARKER}%x1f%H%x1f%h%x1f%an%x1f%cr%x1f%s"),
        "--".to_owned(),
        path_str,
    ]
}

fn run_git_log_follow(clean_root: &Path, clean_rel: &Path) -> (Vec<TimelineCommit>, Option<String>) {
    let mut args = build_git_log_follow_args(clean_rel);
    if clean_root.join(clean_rel).is_dir() {
        args.remove(1); // --follow only applies to single files.
    }
    match Command::new("git").args(&args).current_dir(clean_root).output() {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let fallback = clean_rel.to_string_lossy().replace('\\', "/");
            (parse_git_log_output(&stdout, &fallback), None)
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            if stderr.contains("not a git repository") || stderr.contains("does not have any commits yet") {
                (Vec::new(), None)
            } else {
                (Vec::new(), (!stderr.is_empty()).then_some(stderr))
            }
        }
        Err(e) => (Vec::new(), Some(format!("git log failed: {e}"))),
    }
}

/// Parses `--pretty=format:__RSCODE_COMMIT__\x1f%H\x1f%h\x1f%an\x1f%cr\x1f%s --name-only` output.
#[must_use]
pub fn parse_git_log_output(stdout: &str, fallback_rel_path: &str) -> Vec<TimelineCommit> {
    let mut commits = Vec::new();
    let mut pending: Option<TimelineCommit> = None;
    for raw in stdout.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix(COMMIT_MARKER) {
            if let Some(prev) = pending.take() {
                commits.push(prev);
            }
            let mut parts = rest.trim_start_matches('\x1f').split('\x1f');
            let hash = parts.next().unwrap_or("").to_owned();
            if hash.is_empty() {
                continue;
            }
            let short_hash = parts.next().filter(|s| !s.is_empty())
                .map_or_else(|| hash.chars().take(7).collect(), ToOwned::to_owned);
            pending = Some(TimelineCommit {
                hash,
                short_hash,
                author: parts.next().unwrap_or("").to_owned(),
                date_label: parts.next().unwrap_or("").to_owned(),
                subject: parts.next().unwrap_or("").to_owned(),
                rel_path_at_commit: fallback_rel_path.to_owned(),
            });
        } else if let Some(cur) = pending.as_mut() {
            cur.rel_path_at_commit = line.replace('\\', "/");
        }
    }
    if let Some(last) = pending {
        commits.push(last);
    }
    commits
}

/// Renders the `Timeline` pane refresh icon button inside the accordion header.
pub fn render_timeline_toolbar(
    ui: &mut Ui<'_>,
    colors: &WorkbenchColors,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> bool {
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let (_, resp) = ui.container(Style::row().size(18, 18).rounded(3).center())
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            render_codicon(ui, icons, font_kinds, "refresh", "↻", 12.0, muted);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

/// Renders the `Timeline` commit history rows without blocking or allocating on steady frames.
pub fn render_timeline_rows(
    ui: &mut Ui<'_>,
    state: &TimelineViewState,
    has_active_file: bool,
    colors: &WorkbenchColors,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> TimelineAction {
    let fg = to_cpui_color(colors.side_bar_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let accent = to_cpui_color(colors.activity_bar_active_border);

    let empty_msg = if !has_active_file {
        Some("No active editor.")
    } else if state.loading && state.commits.is_empty() {
        Some("Loading history...")
    } else if let Some(err) = state.error.as_deref() {
        Some(err)
    } else if state.commits.is_empty() {
        Some("No Git history for this file.")
    } else {
        None
    };
    if let Some(msg) = empty_msg {
        ui.container(Style::column().fill().p(12)).children(|ui| {
            ui.text(msg).text_sm().text_color(muted);
        });
        return TimelineAction::None;
    }

    let row_radius = if crate::vsc_ui::VscPalette::current().modern_ui {
        4.0
    } else {
        0.0
    };
    let mut action = TimelineAction::None;
    crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
        ui.container(Style::column().w_fill().px(4).py(2)).children(|ui| {
            for (idx, commit) in state.commits.iter().enumerate() {
                let (_, resp) = ui.key(idx as u64 + 40_000, |ui| {
                    ui.container(
                        Style::row().w_fill().h(TIMELINE_ROW_HEIGHT).px(6).gap(6)
                            .rounded(row_radius)
                            .items_center().justify_between().overflow_hidden(),
                    )
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        ui.row().gap(5).items_center().children(|ui| {
                            render_codicon(ui, icons, font_kinds, "git-commit", "●", 12.0, accent);
                            ui.text(commit.subject.as_str()).text_size(12).truncate().text_color(fg);
                        });
                        ui.text(commit.date_label.as_str()).text_size(10).text_color(muted);
                    })
                });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    action = TimelineAction::OpenCommitDiff(idx);
                }
            }
        });
    });
    action
}

/// Renders the `Timeline` pane inside Explorer's accordion stack or as a standalone slot view.
pub(crate) fn render_timeline_pane(app: &mut WorkbenchApp, ui: &mut Ui<'_>) {
    let tab = app.editor_groups.active_group().and_then(EditorGroup::active_tab_ref);
    if app.explorer_panes.ux.timeline_target.as_ref().is_some_and(|(_, _, id)| *id != tab.map(|t| t.id)) {
        app.explorer_panes.ux.timeline_target = None;
    }
    let target = app.explorer_panes.ux.timeline_target.as_ref();
    let folder = target.is_some_and(|(_, dir, _)| *dir);
    let path = target.map(|(p, _, _)| p.as_path()).or_else(|| tab.map(|t| t.rel_path.as_path()));
    let has_file = path.is_some();
    if let Some(file_path) = path
        && let Some((root, rel)) = resolve_timeline_pair(&app.multi_root.workspace, app.workspace_index.as_ref(), file_path)
    {
        let wake_slot = std::sync::Arc::clone(&app.shared_waker);
        app.timeline_state.ensure_history(root, rel, false, move || {
            Box::new(move || {
                if let Ok(g) = wake_slot.lock() && let Some(w) = g.as_ref() { w.wake(); }
            })
        });
    }
    if !folder && let Some(file_path) = path && let Some((root, rel)) = resolve_timeline_pair(&app.multi_root.workspace, app.workspace_index.as_ref(), file_path)
        && !app.timeline_state.local_history().matches_resource(root, rel)
    {
        let wake = app.make_wake_cb();
        app.timeline_state.local_history_mut().ensure_entries(&root.join(rel), false, wake);
    }
    let local_entries = app.timeline_state.local_history().entries();
    let has_local = has_file && !folder && !local_entries.is_empty();
    let icons = if app.is_dark_theme { &app.icon_theme_dark } else { &app.icon_theme_light };
    let mut local_act = crate::local_history_ui::LocalHistoryRowAction::None;
    let mut git_act = TimelineAction::None;
    if has_local {
        crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
            ui.container(Style::column().w_fill().py(2)).children(|ui| {
                local_act = crate::local_history_ui::render_local_history_rows(
                    ui,
                    local_entries,
                    &app.colors,
                    icons,
                    app.font_kinds,
                );
                if !app.timeline_state.commits().is_empty() {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(1)
                            .my(2)
                            .bg(to_cpui_color(app.colors.side_bar_border)),
                    )
                    .children(|_| {});
                    git_act = render_timeline_rows(ui, &app.timeline_state, has_file, &app.colors, icons, app.font_kinds);
                }
            });
        });
    } else {
        git_act = render_timeline_rows(ui, &app.timeline_state, has_file, &app.colors, icons, app.font_kinds);
    }
    match local_act {
        crate::local_history_ui::LocalHistoryRowAction::None => {}
        crate::local_history_ui::LocalHistoryRowAction::CompareWithFile(idx) => {
            app.timeline_state.local_history().spawn_load(idx, false, false, app.make_wake_cb());
        }
        crate::local_history_ui::LocalHistoryRowAction::CompareWithPrevious(idx) => {
            app.timeline_state.local_history().spawn_load(idx, true, false, app.make_wake_cb());
        }
        crate::local_history_ui::LocalHistoryRowAction::RestoreContents(idx) => {
            app.timeline_state.local_history().spawn_load(idx, false, true, app.make_wake_cb());
        }
        crate::local_history_ui::LocalHistoryRowAction::DeleteEntry(idx) => {
            app.timeline_state.local_history().spawn_delete(idx, app.make_wake_cb());
        }
    }
    match git_act {
        TimelineAction::None => {}
        TimelineAction::Refresh => app.refresh_timeline_history(),
        TimelineAction::OpenCommitDiff(idx) if folder => {
            if let Some(commit) = app.timeline_state.commits().get(idx) {
                let hash = commit.hash.clone();
                app.execute_command(rscode_workspace::CommandId::VIEW_SCM);
                app.apply_scm_action(crate::scm_view::ScmAction::SelectCommit(hash));
            }
        }
        TimelineAction::OpenCommitDiff(idx) => app.timeline_state.spawn_load_blob(idx, app.make_wake_cb()),
    }
}

/// Renders the standalone `Timeline` view (with header + refresh button) inside a relocated slot.
pub(crate) fn render_timeline_view(app: &mut WorkbenchApp, ui: &mut Ui<'_>) {
    let mut refresh = false;
    ui.container(Style::column().fill().overflow_hidden()).children(|ui| {
        ui.container(Style::row().w_fill().h(22).px(8).items_center().justify_between()).children(|ui| {
            ui.text("TIMELINE").text_size(11).font_semibold().text_color(to_cpui_color(app.colors.tab_inactive_fg));
            let icons = if app.is_dark_theme { &app.icon_theme_dark } else { &app.icon_theme_light };
            refresh = render_timeline_toolbar(ui, &app.colors, icons, app.font_kinds);
        });
        render_timeline_pane(app, ui);
    });
    if refresh {
        app.refresh_timeline_history();
    }
}

/// Resolves `(repo_root, root_rel_path)` for `file_path` without borrowing `timeline_state`.
fn resolve_timeline_pair<'a>(
    multi_root: &'a rscode_workspace::MultiRootWorkspace,
    ws_index: Option<&'a rscode_workspace::WorkspaceIndex>,
    file_path: &'a Path,
) -> Option<(&'a Path, &'a Path)> {
    if multi_root.roots().len() >= 2
        && let Some(owner) = multi_root.owner_root_for_path(file_path)
        && let Ok(rel) = file_path.strip_prefix(&owner.root_path)
    {
        return Some((owner.root_path.as_path(), rel));
    }
    let root = ws_index?.root();
    let rel = file_path.strip_prefix(root).unwrap_or(file_path);
    Some((root, rel))
}

impl WorkbenchApp {
    pub(crate) fn open_explorer_timeline(&mut self, mut path: PathBuf, folder: bool) {
        use crate::{explorer::ExplorerPaneId, view_containers::{ViewContainerId, ViewSlot}};
        if path.as_os_str().is_empty() { path.push("."); }
        let tab = self.editor_groups.active_group().and_then(EditorGroup::active_tab_ref).map(|t| t.id);
        self.explorer_panes.ux.timeline_target = Some((path, folder, tab));
        if self.view_containers.slot_of(&ViewContainerId::Timeline) == ViewSlot::PrimarySideBar {
            self.explorer_panes.set_visible(ExplorerPaneId::Timeline, true);
            self.explorer_panes.set_expanded(ExplorerPaneId::Timeline, true);
        } else {
            self.reveal_view_slot(&ViewContainerId::Timeline);
        }
    }

    /// Forces a background `git log --follow` refresh for the active editor file.
    pub fn refresh_timeline_history(&mut self) {
        let Some(file_path) = self.explorer_panes.ux.timeline_target.as_ref().map(|(p, _, _)| p.as_path())
            .or_else(|| self.editor_groups.active_group().and_then(EditorGroup::active_tab_ref).map(|t| t.rel_path.as_path())) else { return };
        let Some((root, rel)) = resolve_timeline_pair(&self.multi_root.workspace, self.workspace_index.as_ref(), file_path) else { return };
        let wake_slot = std::sync::Arc::clone(&self.shared_waker);
        self.timeline_state.ensure_history(root, rel, true, move || {
            Box::new(move || {
                if let Ok(g) = wake_slot.lock() && let Some(w) = g.as_ref() { w.wake(); }
            })
        });
    }

    /// Non-blocking drain of completed `Timeline` history & blob events.
    pub(crate) fn poll_timeline_updates(&mut self) {
        let mut blob_events = Vec::new();
        self.timeline_state.drain_events(&mut blob_events);
        for evt in blob_events {
            if let TimelineEvent::Blob { rel_path, short_hash, subject, bytes, error } = evt {
                if let Some(err) = error {
                    self.last_settings_error = Some(err);
                } else {
                    self.open_timeline_diff_tab(&rel_path, &short_hash, &subject, &bytes);
                }
            }
        }
        self.poll_local_history_updates();
    }

    /// Opens a pure-CPU dual-pane Diff tab comparing a historical Git commit revision
    /// (left read-only) against the live working tree buffer (right editable).
    pub fn open_timeline_diff_tab(&mut self, rel_path: &Path, short_hash: &str, subject: &str, commit_bytes: &[u8]) -> Option<u64> {
        let (root, rel_in_root) = if self.multi_root.workspace.roots().len() >= 2
            && let Some(owner) = self.multi_root.workspace.owner_root_for_path(rel_path)
            && let Ok(r) = rel_path.strip_prefix(&owner.root_path)
        {
            (owner.root_path.clone(), r.to_path_buf())
        } else {
            let root = self.workspace_index.as_ref()?.root().to_path_buf();
            let r = rel_path.strip_prefix(&root).unwrap_or(rel_path).to_path_buf();
            (root, r)
        };
        let abs = root.join(&rel_in_root);
        if !self.path_to_buffer.contains_key(rel_path) && abs.is_file() {
            let _ = self.open_buffer_from_disk(&rel_in_root);
        }
        let (r_rope, r_ver) = self.path_to_buffer.get(rel_path)
            .and_then(|id| self.buffers.get(id))
            .map(|e| (e.buffer.rope().clone(), e.buffer.version()))
            .unwrap_or_else(|| (ropey::Rope::new(), 1));
        let left_text = String::from_utf8_lossy(commit_bytes).replace("\r\n", "\n");
        let left_rope = ropey::Rope::from_str(&left_text);
        let diff_id = self.next_diff_id;
        self.next_diff_id += 1;
        let mut state = crate::DiffTabState::new(
            diff_id, rel_path.to_path_buf(), crate::DiffSource::Timeline,
            short_hash.to_owned(), "Working Tree".to_owned(), left_rope, None, Some(&r_rope),
        );
        state.recompute_if_needed(Some(&r_rope), r_ver);
        self.diff_tabs.insert(diff_id, state);
        let file_name = rel_path.file_name().and_then(|n| n.to_str()).unwrap_or("diff");
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = crate::EditorTab {
            id: tab_id,
            title: format!("{file_name} ({short_hash})"),
            rel_path: rel_path.to_path_buf(),
            language: rscode_syntax::LanguageId::from_path(rel_path),
            kind: crate::TabKind::Diff { diff_id },
            is_preview: true,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: rscode_core::LineEnding::Lf,
            breadcrumbs: vec![
                rel_path.to_string_lossy().into_owned(),
                if subject.is_empty() { format!("{short_hash} ↔ Working Tree") } else { format!("{short_hash} ({subject}) ↔ Working Tree") },
            ],
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_group_mut() {
            group.open_or_focus(tab, true);
        }
        self.prune_unreferenced_diff_tabs();
        self.terminal_focused = false;
        self.editor_focused = false;
        self.diff_focused = true;
        self.focus_diff_pending = true;
        Some(diff_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_log_output_including_follow_renames() {
        let sample = concat!(
            "__RSCODE_COMMIT__\x1f1111111111111111\x1f1111111\x1fAlice\x1f2 hours ago\x1fRename module\n",
            "src/new_name.rs\n\n",
            "__RSCODE_COMMIT__\x1f2222222222222222\x1f2222222\x1fBob\x1f3 days ago\x1fInitial commit\n",
            "src/old_name.rs\n",
        );
        let parsed = parse_git_log_output(sample, "src/fallback.rs");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].short_hash, "1111111");
        assert_eq!(parsed[0].rel_path_at_commit, "src/new_name.rs");
        assert_eq!(parsed[1].rel_path_at_commit, "src/old_name.rs");
    }

    #[test]
    fn build_git_log_follow_args_strips_windows_verbatim_prefix() {
        let args = build_git_log_follow_args(Path::new(r"\\?\C:\repo\src\lib.rs"));
        assert!(args.iter().all(|a| !a.starts_with(r"\\?\")));
        assert_eq!(args.first().map(String::as_str), Some("log"));
        assert_eq!(args.get(1).map(String::as_str), Some("--follow"));
    }
}
