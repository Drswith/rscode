//! `SOURCE CONTROL PROVIDERS` overview list for multi-repository workspaces (`DRS-330`).

use crate::explorer::row::ROW_HEIGHT;
use std::fmt::Write as _;

use cpui::{Color, CursorIcon, Style, Ui};
use rscode_theme::VsCodeIconTheme;
use rscode_workspace::{GitScmSnapshot, RootId};

use crate::{WorkbenchFontKinds, render_codicon, transparent};

/// Cached per-repository state rendered inside multi-repo Source Control.
#[derive(Clone, Debug)]
pub struct ScmRepoEntry {
    /// Owning workspace root ID.
    pub root_id: RootId,
    /// Disambiguated workspace folder label (e.g. `"alpha"` / `"beta"`).
    pub display_name: String,
    /// Whether this repository section is expanded.
    pub expanded: bool,
    /// Draft commit message scoped to this repository.
    pub commit_message: String,
    /// Latest snapshot received from `MultiRootGitAggregator`.
    pub snapshot: Option<GitScmSnapshot>,
    /// Pre-formatted branch label (zero steady-frame alloc).
    pub branch_label: String,
    /// Pre-formatted change count badge string (zero steady-frame alloc).
    pub badge_str: String,
    /// Pre-formatted `Staged Changes (N)` header string.
    pub staged_header: String,
    /// Pre-formatted `Changes (N)` header string.
    pub changes_header: String,
}

impl ScmRepoEntry {
    /// Creates an empty, expanded repository entry.
    #[must_use]
    pub fn new(root_id: RootId, display_name: String) -> Self {
        Self {
            root_id,
            display_name,
            expanded: true,
            commit_message: String::new(),
            snapshot: None,
            branch_label: "main".to_owned(),
            badge_str: String::new(),
            staged_header: "Staged Changes (0)".to_owned(),
            changes_header: "Changes (0)".to_owned(),
        }
    }

    /// Updates snapshot and all cached strings once (zero steady-frame allocations).
    pub fn set_snapshot(&mut self, snap: GitScmSnapshot) {
        let staged_len = snap.staged.len();
        let wt_len = snap.working_tree.len();
        let total = staged_len + wt_len;

        self.badge_str.clear();
        if total > 0 {
            let _ = write!(&mut self.badge_str, "{total}");
        }
        self.staged_header.clear();
        let _ = write!(&mut self.staged_header, "Staged Changes ({staged_len})");
        self.changes_header.clear();
        let _ = write!(&mut self.changes_header, "Changes ({wt_len})");
        self.branch_label.clear();
        if let Some(b) = &snap.branch {
            self.branch_label.push_str(b);
        } else {
            self.branch_label.push_str("DETACHED");
        }
        if snap.ahead > 0 || snap.behind > 0 {
            let _ = write!(&mut self.branch_label, " ↑{} ↓{}", snap.ahead, snap.behind);
        }
        self.snapshot = Some(snap);
    }

    /// Returns total uncommitted changes (`staged + working_tree`).
    #[must_use]
    pub fn change_count(&self) -> usize {
        self.snapshot
            .as_ref()
            .map_or(0, |s| s.staged.len() + s.working_tree.len())
    }
}

/// Renders the `SOURCE CONTROL PROVIDERS` overview section when `>= 2` repos exist.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_providers_overview(
    ui: &mut Ui<'_>,
    entries: &[ScmRepoEntry],
    selected: Option<RootId>,
    expanded: &mut bool,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    active_bg: Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> Option<RootId> {
    let mut clicked = None;
    ui.column().w_fill().px(4).gap(1).children(|ui| {
        let (_, hdr_resp) = ui
            .container(Style::row().w_fill().h(ROW_HEIGHT).px(4).gap(4).items_center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(
                    ui,
                    icons,
                    font_kinds,
                    if *expanded { "chevron-down" } else { "chevron-right" },
                    if *expanded { "▾" } else { "▸" },
                    12.0,
                    muted,
                );
                ui.text("SOURCE CONTROL PROVIDERS")
                    .text_size(11)
                    .font_semibold()
                    .truncate()
                    .text_color(fg);
            });
        if hdr_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if hdr_resp.clicked() {
            *expanded = !*expanded;
        }

        if *expanded {
            for entry in entries {
                let is_sel = selected == Some(entry.root_id);
                let (_, row_resp) = ui.key(500_000 + entry.root_id.0, |ui| {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(ROW_HEIGHT)
                            .pl(12)
                            .pr(6)
                            .gap(6)
                            .items_center()
                            .justify_between()
                            .bg(if is_sel { active_bg } else { transparent() }),
                    )
                    .hover(|s| if is_sel { s } else { s.bg(hover_bg) })
                    .children_with_response(|ui| {
                        ui.row().gap(5).items_center().overflow_hidden().children(|ui| {
                            render_codicon(ui, icons, font_kinds, "repo", "⑂", 12.0, muted);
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
                        if !entry.badge_str.is_empty() {
                            ui.text(entry.badge_str.as_str())
                                .text_size(10)
                                .font_semibold()
                                .text_color(muted);
                        }
                    })
                });
                if row_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if row_resp.clicked() {
                    clicked = Some(entry.root_id);
                }
            }
        }
    });
    clicked
}

#[test]
fn repo_updates_reuse_unchanged_snapshots_and_refresh_badges() {
    use rscode_workspace::{GitFileStatus, ScmFileEntry};

    let mut view = super::ScmViewState::default();
    let mut snap = GitScmSnapshot {
        branch: Some("main".into()),
        ..Default::default()
    };
    view.sync_multi_repos(vec![
        (RootId(1), "a".into(), Some(snap.clone())),
        (RootId(2), "b".into(), Some(snap.clone())),
    ]);
    view.repo_entries[1].commit_message = "draft".into();
    let branch = |e: &ScmRepoEntry| e.snapshot.as_ref().unwrap().branch.as_ref().unwrap().as_ptr();
    let original = [branch(&view.repo_entries[0]), branch(&view.repo_entries[1])];
    view.update_repo_snapshots([(RootId(2), &snap)].into_iter());
    assert_eq!(branch(&view.repo_entries[1]), original[1]);
    snap.working_tree.push(ScmFileEntry {
        rel_path: "x".into(), status: GitFileStatus::Modified, staged: false, old_path: None,
    });
    view.update_repo_snapshots([(RootId(2), &snap)].into_iter());
    assert_eq!(view.uncommitted_badge_str(), Some("1"));
    snap.working_tree[0].status = GitFileStatus::Deleted;
    view.update_repo_snapshots([(RootId(2), &snap)].into_iter());
    assert_eq!(view.repo_entries[1].snapshot.as_ref(), Some(&snap));
    assert_eq!(view.repo_entries[1].commit_message, "draft");
    assert_eq!(branch(&view.repo_entries[0]), original[0]);
    snap.working_tree.clear();
    view.update_repo_snapshots([(RootId(2), &snap)].into_iter());
    assert_eq!(view.uncommitted_badge_str(), None);
}
